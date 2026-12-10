const assert = require('node:assert/strict');
const test = require('node:test');
const { deviceRecords, installMock, sdkModule } = require('./mock.cjs');
const { ALLBlue, AbortController, AccessRequest, ProcessNetworkBinding, WifiHotspot,
  netDevice, supportedTransports, supportsTransport } = sdkModule('Public');

test('discovery and snapshots preserve all canonical transport selectors and endpoint types', async () => {
  const mock = installMock();
  const selectors = ['all', 'ble', 'classic', 'usb', 'serial', 'net'];
  assert.deepEqual([...ALLBlue.supportedTransports()], selectors.slice(1));
  assert.deepEqual([...supportedTransports()], selectors.slice(1));
  assert.ok(supportsTransport('all'));
  for (const [code, transport] of selectors.entries()) {
    assert.ok(ALLBlue.supportsTransport(transport));
    const list = await ALLBlue.devices({ transport });
    assert.equal(list.length, code === 0 ? 5 : 1);
    const stream = ALLBlue.discover({ transport });
    const reader = stream.getReader();
    const device = (await reader.read()).value;
    assert.equal(mock.discoveries.at(-1).transport, code);
    assert.deepEqual(device, list[0]);
    assert.equal(device.toEndpoint().transport, code === 0 ? 'ble' : transport);
    await reader.cancel();
  }
  assert.equal(mock.discoveryListeners.length, 0);
  mock.supportedTransports = () => 1;
  assert.equal(ALLBlue.supportsTransport('all'), false);
  assert.equal(ALLBlue.supportsTransport('ble'), false);
});

test('discovery filters sanitized strings and leaves binary advertisements unchanged', async () => {
  installMock();
  const list = await ALLBlue.devices();
  assert.equal(list[0].name, 'BLE Printer');
  assert.equal(list[0].id, 'B');
  assert.equal(list[0].detail.localName, 'Printer');
  assert.equal(list[0].detail.address, '00:01');
  assert.deepEqual(list[0].detail.manufacturerData, deviceRecords[0].detail.manufacturerData);
  assert.equal(list[2].name, null);
  assert.equal(list[2].toEndpoint().serialNumber, 'usb');
  assert.equal(list[3].toEndpoint().path, '/dev/tty0');
  assert.equal(list[4].detail.hostname, 'Printer');
  const net = netDevice({ ...deviceRecords[4].detail, host: '::1' });
  assert.equal(net.id, 'tcp://[::1]:9000');
  assert.equal(net.name, 'Print service');
  const stream = ALLBlue.discover({ filter: device => device.name === 'BLE Printer' });
  assert.equal((await stream.getReader().read()).value.id, 'B');
  await stream.cancel();
});

test('watchers select Classic/Net discovery options, report activity and stop on abort', async () => {
  const mock = installMock();
  const abort = new AbortController();
  const watch = ALLBlue.watch({ classic: { includeCached: false }, interactive: true, signal: abort.signal });
  const result = await new Promise(resolve => watch.listen({ onData: resolve }));
  assert.equal(result.transport, 'classic');
  assert.equal(mock.discoveries[0].options.classic.includeCached, false);
  assert.ok(await ALLBlue.isDiscovering());
  abort.abort();
  await watch.close();
  assert.equal(await ALLBlue.isDiscovering(), false);
  const net = ALLBlue.discover({ net: { mdnsServiceTypes: ['_printer._tcp.local'] } });
  assert.equal((await net.getReader().read()).value.transport, 'net');
  await net.cancel();
  const activity = ALLBlue.watchDiscoveryState('usb');
  assert.deepEqual(await activity.getReader().read(), { done: false, value: true });
  assert.equal(mock.discoveringTransport, 3);
  await activity.cancel();
  const adapter = ALLBlue.ble.watchAdapterState();
  assert.equal(await ALLBlue.ble.adapterState(), 'on');
  assert.equal((await adapter.getReader().read()).value, 'off');
  await adapter.cancel();
  const accessories = ALLBlue.classic.watchAccessories();
  assert.equal((await accessories.getReader().read()).value.device.transport, 'classic');
  await accessories.cancel();
  await ALLBlue.classic.showAccessoryPicker({ timeoutMs: 42 });
  assert.equal(mock.accessoryTimeout, 42);
});

test('preflight access, explicit prompts, process binding and hotspot helpers', async () => {
  const mock = installMock();
  const endpoint = { transport: 'classic', deviceId: 'C' };
  const pair = AccessRequest.pair(endpoint, { timeoutMs: 40, handler: () => ({ decision: 'accept' }) });
  assert.deepEqual(pair.handler({ kind: 'confirm', deviceId: 'C' }), { decision: 'accept' });
  assert.equal(AccessRequest.localNetwork().operation, 'localNetwork');
  assert.equal(AccessRequest.select(endpoint).operation, 'select');
  assert.equal(AccessRequest.discover('net').transport, 'net');
  assert.equal((await ALLBlue.accessStatus(pair)).status, 'permissionNeeded');
  assert.equal(mock.accessCall.interactive, false);
  assert.equal((await ALLBlue.requestAccess(AccessRequest.open(endpoint))).endpoint, endpoint);
  assert.equal(mock.accessCall.interactive, true);
  assert.equal((await ALLBlue.access(AccessRequest.discover('all'), { interactive: true })).status, 'ready');
  assert.equal((await ALLBlue.net.interfaces())[0].localIp, '127.0.0.1');
  const target = { binding: { interfaceIndex: 1 } };
  const lease = await ProcessNetworkBinding.acquire(target);
  assert.equal(mock.bound, target);
  await Promise.all([lease.close(), lease.close()]);
  assert.equal(mock.bindCloses, 1);
  assert.equal((await WifiHotspot.scan({ timeoutMs: 7 }))[0].ssid, 'Printer');
  assert.equal(mock.scanTimeout, 7);
  assert.equal((await WifiHotspot.currentNetwork()).ssid, 'Printer');
  const hotspot = await WifiHotspot.connect({ ssid: 'Printer', joinOnce: true });
  assert.equal(hotspot.info.binding.interfaceIndex, 1);
  const state = hotspot.watchState().getReader();
  assert.equal((await state.read()).value, 'connected');
  await hotspot.close();
  assert.equal((await state.read()).done, true);
  assert.ok(mock.wifiClosed);
  WifiHotspot.cancelConnect();
  assert.ok(mock.wifiCancelled);
});
