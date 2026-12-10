const assert = require('node:assert/strict');
const test = require('node:test');
const { installMock, sample, sdkModule } = require('./mock.cjs');
const sdk = sdkModule('Public');
const { ALLBlueHidDevice, AbortController, HidDisconnectedError, HidInvalidArgumentError, HidPacketTooBigError,
  HidNotFoundError, decodeHidReportFrame, encodePrefixedHidReport, normalizeFeatureReportPayload,
  openCustomHidLoopback, validateReportId } = sdk;

test('HID discovery preserves descriptor fields, supports filters, and removes only text NULs', async () => {
  const mock = installMock();
  const devices = await ALLBlueHidDevice.devices(info => info.vid === 42);
  assert.equal(devices.length, 1);
  assert.deepEqual(devices[0], {
    id: 'H', path: '/devices/hid0', vid: 42, pid: 123, releaseNumber: 3, usagePage: 1, usage: 2, busType: 'usb',
    serialNumber: 'unit', manufacturer: 'OEM', product: null,
    maxInputReportLen: 64, maxOutputReportLen: 64, maxFeatureReportLen: 64,
  });
  assert.equal(await ALLBlueHidDevice.isDiscovering(), false);
  const listing = ALLBlueHidDevice.discover({ interactive: true, queueCapacity: 99, filter: info => info.pid === 123 });
  const activity = ALLBlueHidDevice.watchDiscoveryState().getReader();
  assert.equal((await activity.read()).value, true);
  await activity.cancel();
  assert.ok(await ALLBlueHidDevice.isDiscovering());
  assert.deepEqual((await listing.getReader().read()).value, devices[0]);
  assert.deepEqual(mock.hidDiscovery, { interactive: true, capacity: 99 });
  await listing.cancel();
  assert.equal(await ALLBlueHidDevice.isDiscovering(), false);

  const retry = { maxAttempts: 2, delayMs: 4, timeoutMs: 100 };
  const filters = [{ vendorId: 42, productId: 123 }];
  await (await ALLBlueHidDevice.open(devices[0], { interactive: true, retry, filters })).close();
  assert.deepEqual(mock.hidArgs, { path: '/devices/hid0', options: { interactive: true, retry, signal: undefined }, filters });
  await assert.rejects(ALLBlueHidDevice.open('H\0ignored'), HidInvalidArgumentError);
  await assert.rejects(ALLBlueHidDevice.open(''), HidInvalidArgumentError);
  await (await openCustomHidLoopback()).close();
});

test('HID input, output, feature I/O, and write lifecycle retain the report ID separately', async () => {
  const mock = installMock();
  const device = await ALLBlueHidDevice.open('H');
  const reader = device.watchInputReports({ queueCapacity: 3 }).getReader();
  assert.equal(mock.hid.capacity, 3);
  assert.equal(await device.writeOutputReport(42, sample), 4);
  assert.deepEqual(mock.hid.output, { reportId: 42, payload: sample });
  mock.hid.watchers[0].push({ reportId: 42, data: sample });
  assert.deepEqual((await reader.read()).value, { reportId: 42, data: sample });
  assert.deepEqual(await device.readInputReport(1, { timeoutMs: 22 }), { reportId: 42, data: sample.subarray(0, 1) });
  assert.equal(mock.hid.timeoutMs, 22);
  await device.sendFeatureReport(0, sample);
  assert.deepEqual(await device.getFeatureReport(0, 4), sample);
  await assert.rejects(device.getFeatureReport(1, 4), HidNotFoundError);
  await assert.rejects(device.sendFeatureReport(256, sample), HidInvalidArgumentError);
  await assert.rejects(device.readInputReport(-1), HidInvalidArgumentError);
  let submitted = 0;
  const report = await device.writeReport(42, sample, { onSubmitted: () => { submitted++; } });
  assert.equal(submitted, 1);
  assert.equal(report.reportId, 42);
  assert.equal(report.confirmation, 'osAccepted');
  assert.equal(report.confirmedBytes, 4);
  device.cancelWrites();
  await device.clearReadBuffer();
  assert.ok(mock.hid.cancelled);
  assert.ok(mock.hid.cleared);
  await Promise.all([device.close(), device.close()]);
  assert.equal((await reader.read()).done, true);
  assert.equal(mock.hid.closeCalls, 1);
  await assert.rejects(device.watchInputReports().getReader().read(), HidDisconnectedError);
});

test('HID handles cancellation and frames numbered and unnumbered reports', async () => {
  const mock = installMock();
  const device = await ALLBlueHidDevice.open('H');
  const abort = new AbortController();
  mock.hid.readInputReport = () => new Promise(() => {});
  const read = device.readInputReport(2, { signal: abort.signal });
  abort.abort();
  await assert.rejects(read, error => error.status === -11);
  await device.close();
  assert.equal(mock.hid.closeCalls, 1);

  for (const id of [0, 1, 255]) {
    const frame = encodePrefixedHidReport(id, sample);
    assert.deepEqual(decodeHidReportFrame(frame, id !== 0), { reportId: id, data: sample });
    assert.deepEqual(normalizeFeatureReportPayload(id, frame, 4), sample);
  }
  assert.throws(() => validateReportId(-1), HidInvalidArgumentError);
  assert.throws(() => decodeHidReportFrame(new Uint8Array(), true), HidInvalidArgumentError);
  assert.throws(() => normalizeFeatureReportPayload(0, sample, 3), HidPacketTooBigError);
});
