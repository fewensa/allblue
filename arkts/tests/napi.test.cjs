const assert = require('node:assert/strict');
const test = require('node:test');
const { sample, sdkModule } = require('./mock.cjs');
const { ALLBlue, ALLBlueHidDevice, AbortController, AccessRequest, BleUuidMatch, HidPermissionError,
  openCustomHidLoopback, PermissionError, WifiHotspot, UnsupportedError } = sdkModule('Public');
const { NapiApi } = sdkModule('Napi');
const { bindNative } = sdkModule('Native');

class BridgeMock {
  constructor() {
    this.calls = [];
    this.subscriptions = [];
    this.removed = [];
    this.results = new Map([
      ['open', { handle: 10, state: 1, maxPacketSize: 64 }],
      ['openLoopback', { handle: 10, state: 1, maxPacketSize: 64 }],
      ['createOpenControl', 40], ['hidCreateOpenControl', 41], ['hidOpen', 11], ['hidOpenLoopback', 11],
      ['close', { state: 3, maxPacketSize: 64, disconnectKind: 1 }], ['write', 4], ['hidWrite', 4],
      ['read', sample], ['hidRead', { reportId: 7, data: sample }],
      ['bleWrite', { outcome: 0, confirmation: 2, status: 0, confirmedBytes: 4, unsubmittedBytes: 0,
        submittedUnknownBytes: 0, observesSubmission: true }],
      ['requestAccess', { state: 0, endpoint: { kind: 1, deviceId: 'prepared' } }],
    ]);
    this.results.set('writeReport', this.results.get('bleWrite'));
  }
  supportedTransports() { return 62; }
  channelSnapshot(handle) {
    assert.equal(handle, 10);
    return { state: 1, maxPacketSize: 70 };
  }
  cancelWrites(handle) { this.calls.push(['cancelWrites', { handle }]); }
  cancelOpen(handle) { this.calls.push(['cancelOpen', { handle }]); }
  async invoke(operation, args) {
    this.calls.push([operation, args]);
    args.onSubmitted?.();
    const result = this.results.get(operation);
    if (result instanceof Error) throw result;
    return result;
  }
  async subscribe(operation, args, callback) {
    const id = this.subscriptions.length + 100;
    this.subscriptions.push({ operation, args, callback, id });
    return id;
  }
  async unsubscribe(handle) { this.removed.push(handle); }
}

function install() {
  const mock = new BridgeMock();
  bindNative(new NapiApi(mock));
  return mock;
}

test('open dispatch maps all endpoint schemas including UDP listen, BLE profiles and native close snapshots', async () => {
  const mock = install();
  const endpoints = [
    { transport: 'ble', deviceId: 'B', preferredMtu: 123, profile: 'fsc-uart', serviceSelectionOrder: 'declarationOrder',
      profileCandidates: [{ service: BleUuidMatch.exact('ff00'), write: BleUuidMatch.prefix('0000ff02') }] },
    { transport: 'classic', deviceId: 'C', readBufferCapacity: 100, overflowPolicy: 'dropOldest' },
    { transport: 'usb', vid: 10, pid: 20, zeroLengthInPolicy: 'emitEmptyPacket', detachKernelDriver: false },
    { transport: 'serial', path: '/dev/tty0', parity: 'even', stopBits: 2, flowControl: 'rts-cts' },
    { transport: 'net', protocol: 'tcp', host: 'localhost', port: 9000, nodelay: false, keepalive: null },
    { transport: 'net', protocol: 'udp', remoteHost: 'localhost', remotePort: 9100, localPort: 9101 },
    { transport: 'net', protocol: 'udp', localPort: 9200 },
  ];
  for (const endpoint of endpoints) {
    const channel = await ALLBlue.open(endpoint);
    assert.equal(channel.state, 'connected');
    assert.equal(channel.maxPacketSize, 70);
    await channel.close();
    assert.equal(channel.state, 'disconnected');
    assert.equal(channel.disconnectReason.kind, 'localClose');
  }
  const payloads = mock.calls.filter(([op]) => op === 'open').map(([, args]) => args.endpoint);
  assert.deepEqual(payloads.map(p => p.kind), [1, 2, 3, 4, 5, 6, 6]);
  assert.deepEqual(payloads[0].profileCandidates[0].service, { kind: 'exact', value: 'ff00' });
  assert.equal(payloads[0].serviceSelectionOrder, 1);
  assert.equal(payloads[0].profile, 2);
  assert.equal(payloads[1].ringCapacity, 100);
  assert.equal(payloads[1].overflowPolicy, 2);
  assert.equal(payloads[2].zeroLengthInPolicy, 1);
  assert.equal(payloads[2].detachKernelDriver, -1);
  assert.equal(payloads[3].parity, 2);
  assert.equal(payloads[3].flowControl, 1);
  assert.equal(payloads[4].enableNagle, true);
  assert.equal(payloads[4].disableKeepalive, true);
  assert.equal(payloads[5].port, 9100);
  assert.equal(payloads[6].host, undefined);
});

test('targeted BLE operations use bleWrite and map native reports and stream terminal errors', async () => {
  const mock = install();
  const ch = await ALLBlue.openBle({ transport: 'ble', deviceId: 'B' });
  let submitted = 0;
  const report = await ch.writeCharacteristicReport(sample, { characteristicUuid: 'ff02', withResponse: false,
    onSubmitted: () => { submitted++; } });
  assert.equal(submitted, 1);
  assert.equal(report.confirmation, 'peerAcknowledged');
  const args = mock.calls.find(([operation]) => operation === 'bleWrite')[1];
  assert.equal(args.characteristicUuid, 'ff02');
  assert.equal(args.withResponse, 0);
  const bytes = ch.watch().getReader();
  const packets = ch.watchPackets().getReader();
  await Promise.resolve();
  const [data, packet] = mock.subscriptions;
  const flow = { kind: 'data', value: { kind: 1, data: sample } };
  data.callback(flow);
  packet.callback(flow);
  assert.equal((await packets.read()).value.kind, 'flowControl');
  data.callback({ kind: 'data', value: { kind: 0, data: sample, remotePort: 42 } });
  assert.deepEqual((await bytes.read()).value, sample);
  data.callback({ kind: 'error', error: Object.assign(new Error('no permission'), { status: -3 }) });
  await assert.rejects(bytes.read(), PermissionError);
  packet.callback({ kind: 'end' });
  assert.equal((await packets.read()).done, true);
  await ch.close();
  assert.deepEqual(mock.removed.sort(), [100, 101]);
});

test('prepared access preserves user options and defers UDP match until the sanitized filter accepts it', async () => {
  const mock = install();
  const endpoint = { transport: 'ble', deviceId: 'B', preferredMtu: 123 };
  const ready = await ALLBlue.requestAccess(AccessRequest.open(endpoint));
  assert.equal(ready.endpoint.deviceId, 'prepared');
  assert.equal(ready.endpoint.preferredMtu, 123);
  assert.equal(endpoint.deviceId, 'B');
  const watcher = ALLBlue.discover({
    net: { stopUdpOnFirstMatch: true, udpProbes: [
      { target: { kind: 'hostSweep', cidr: '192.168.3.0/28', maxHosts: 10 }, port: 800, localPort: 900, payload: sample },
    ] },
    filter: device => device.name === 'Accept',
  }).getReader();
  await new Promise(resolve => setImmediate(resolve));
  const [sub] = mock.subscriptions;
  assert.equal(sub.operation, 'discoverNet');
  assert.equal(sub.args.net.deferUdpMatch, true);
  assert.equal(sub.args.net.udpProbes[0].target, 5);
  assert.equal(sub.args.net.udpProbes[0].responsePort, 900);
  const found = { host: '::1', port: 9100, protocol: 1, bind: { networkHandle: 42 }, txtRecords: [] };
  sub.callback({ kind: 'data', value: { ...found, hostname: 'Skip\0Accept' } });
  sub.callback({ kind: 'data', value: { ...found, hostname: 'Accept\0Skip' } });
  const result = (await watcher.read()).value;
  assert.equal(result.id, 'udp://[::1]:9100');
  assert.equal(result.toEndpoint().bind.networkHandle, 42n);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(mock.calls.filter(([op]) => op === 'acceptUdp'), [['acceptUdp', { handle: sub.id }]]);
  await watcher.cancel();
});

test('HID uses its own control handle and report operations, and surfaces native restrictions', async () => {
  const mock = install();
  const controller = new AbortController();
  const hid = await ALLBlueHidDevice.open('usb-hid', { signal: controller.signal,
    retry: { maxAttempts: 2, delayMs: 1, timeoutMs: 500 } });
  assert.ok(mock.calls.some(([op, args]) => op === 'hidOpen' && args.openControl === 41));
  assert.ok(mock.calls.some(([op, args]) => op === 'hidCloseOpenControl' && args.handle === 41));
  hid.cancelWrites();
  assert.deepEqual(mock.calls.at(-1), ['cancelWrites', { handle: 11 }]);
  assert.equal(await hid.writeOutputReport(7, sample), 4);
  assert.deepEqual(await hid.readInputReport(), { reportId: 7, data: sample });
  mock.results.set('hidRead', Object.assign(new Error('authorization needed'), { status: -3 }));
  await assert.rejects(hid.readInputReport(), HidPermissionError);
  await hid.close();
  await (await openCustomHidLoopback()).close();
  mock.results.set('wifiScan', Object.assign(new Error('requires privileges'), { status: -7 }));
  await assert.rejects(WifiHotspot.scan(), UnsupportedError);
});

test('state subscriptions start with a snapshot and preserve the terminal state when close wins the event race', async () => {
  const mock = install();
  const ch = await ALLBlue.openClassic({ transport: 'classic', deviceId: 'C' });
  const reader = ch.watchState().getReader();
  assert.equal((await reader.read()).value, 'connected');
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(mock.subscriptions[0].operation, 'watchState');
  // The merged N-API state watcher only sends transitions, and completion of
  // a close may be delivered before the queued state change.
  await ch.close();
  assert.equal((await reader.read()).value, 'disconnected');
  assert.equal((await reader.read()).done, true);
  assert.deepEqual(mock.removed, [100]);
});

test('writes cannot overtake the native registration of packet and HID watchers already requested', async () => {
  const mock = install();
  const subscribe = mock.subscribe.bind(mock);
  const channel = await ALLBlue.openClassic({ transport: 'classic', deviceId: 'C' });
  const hid = await ALLBlueHidDevice.open('usb-hid');
  for (const [watch, write, operation] of [
    [() => channel.watch(), () => channel.write(sample), 'write'],
    [() => channel.watchPackets(), () => channel.writeReport(sample), 'writeReport'],
    [() => hid.watchInputReports(), () => hid.writeOutputReport(7, sample), 'hidWrite'],
  ]) {
    let release;
    mock.subscribe = (...args) => new Promise(resolve => {
      release = () => resolve(subscribe(...args));
    });
    const stream = watch();
    const pending = write();
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(typeof release, 'function');
    assert.ok(!mock.calls.some(([op]) => op === operation));
    release();
    await pending;
    assert.ok(mock.calls.some(([op]) => op === operation));
    await stream.cancel();
  }
  await channel.close();
  await hid.close();
});

test('write cancellation also covers writes waiting for watcher registration', async () => {
  const mock = install();
  const subscribe = mock.subscribe.bind(mock);
  const channel = await ALLBlue.openClassic({ transport: 'classic', deviceId: 'C' });
  let release;
  mock.subscribe = (...args) => new Promise(resolve => {
    release = () => resolve(subscribe(...args));
  });
  const stream = channel.watch();
  const pending = channel.writeReport(sample);
  channel.cancelWrites();
  await new Promise(resolve => setImmediate(resolve));
  release();
  const result = await pending;
  assert.equal(result.outcome, 'cancelled');
  assert.equal(result.error.status, -11);
  assert.equal(result.unsubmittedBytes, sample.length);
  assert.ok(!mock.calls.some(([op]) => op === 'writeReport'));
  await channel.write(sample);
  await stream.cancel();
  await channel.close();
});
