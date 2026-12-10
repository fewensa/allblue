const assert = require('node:assert/strict');
const test = require('node:test');
const { installMock, MockChannel, sample, sdkModule } = require('./mock.cjs');
const { ALLBlue, ALLBlueChannel, BleChannel, BleUuidMatch, AbortController, DisconnectedError,
  InvalidArgumentError, isBleChannel, openCustomLoopback } = sdkModule('Public');
const { NativeStatusError } = sdkModule('Native');

test('generic and transport-specific opens preserve endpoint and retry options', async () => {
  const mock = installMock();
  const endpoints = [
    ['openBle', { transport: 'ble', deviceId: 'B', preferredMtu: 123,
      profileCandidates: [{ service: BleUuidMatch.exact('ff00'), write: BleUuidMatch.prefix('0000ff02') }] }],
    ['openClassic', { transport: 'classic', deviceId: 'C', sppUuid: '1101', secure: true }],
    ['openUsb', { transport: 'usb', vid: 10, pid: 20, zeroLengthInPolicy: 'emitEmptyPacket' }],
    ['openSerial', { transport: 'serial', path: '/dev/tty0', baudRate: 115200, parity: 'even' }],
    ['openNet', { transport: 'net', protocol: 'tcp', host: 'localhost', port: 9000, nodelay: true }],
    ['openNet', { transport: 'net', protocol: 'udp', remoteHost: 'localhost', remotePort: 9000 }],
    ['openNet', { transport: 'net', protocol: 'udp', localPort: 9000 }],
  ];
  const retry = { maxAttempts: 2, delayMs: 1, timeoutMs: 200 };
  for (const [method, endpoint] of endpoints) {
    const channel = await ALLBlue[method](endpoint, { retry, interactive: true });
    assert.ok(channel instanceof ALLBlueChannel);
    assert.equal(isBleChannel(channel), endpoint.transport === 'ble');
    assert.equal(mock.opened.at(-1).endpoint, endpoint);
    assert.deepEqual(mock.opened.at(-1).options, { interactive: true, retry, signal: undefined });
    await channel.close();
    const generic = await ALLBlue.open(endpoint);
    assert.equal(generic instanceof BleChannel, endpoint.transport === 'ble');
    await generic.close();
  }
  await assert.rejects(ALLBlue.open(endpoints[0][1], { retry: { ...retry, maxAttempts: 0 } }), InvalidArgumentError);
  await (await openCustomLoopback()).close();
});

test('read/write is async, binary data is preserved, and a report retains native delivery counts', async () => {
  const mock = installMock();
  const channel = await ALLBlue.openBle({ transport: 'ble', deviceId: 'B' });
  assert.equal(channel.state, 'connected');
  assert.equal(channel.maxPacketSize, 80);
  assert.equal(channel.disconnectReason, undefined);
  const raw = mock.opened[0].channel;
  await channel.writeCharacteristic(sample, { mode: 'single-packet', withResponse: false, characteristicUuid: 'ff02' });
  assert.equal(raw.writes[0].mode, 1);
  assert.deepEqual(raw.writes[0].data, sample);
  await channel.writable.getWriter().write(sample);
  assert.equal(raw.writes[1].mode, 0);
  let submitted = 0;
  const report = await channel.writeCharacteristicReport(sample, { mode: 'custom-flow',
    characteristicUuid: 'ff03', onSubmitted: () => { submitted++; } });
  assert.equal(submitted, 1);
  assert.equal(report.outcome, 'success');
  assert.equal(report.confirmation, 'peerAcknowledged');
  assert.equal(report.confirmedBytes, sample.length);
  assert.ok(report.observesSubmission);
  assert.equal(raw.writes[2].mode, 1000);
  assert.equal(raw.writes[2].characteristicUuid, 'ff03');
  const callbackFailure = new Error('test callback');
  await assert.rejects(channel.writeReport(sample, { onSubmitted: () => { throw callbackFailure; } }), callbackFailure);
  raw.writeReport = async () => ({ outcome: 2, confirmation: 1, confirmedBytes: 1, submittedUnknownBytes: null,
    unsubmittedBytes: 2, observesSubmission: false, error: new NativeStatusError(-11, 'interrupted') });
  const halted = await channel.writeReport(sample);
  assert.equal(halted.outcome, 'cancelled');
  assert.equal(halted.confirmation, 'osAccepted');
  assert.equal(halted.confirmedBytes, 1);
  assert.equal(halted.submittedUnknownBytes, null);
  assert.equal(halted.unsubmittedBytes, 2);
  assert.equal(halted.error.status, -11);

  const read = channel.read();
  assert.ok(read instanceof Promise);
  assert.deepEqual(await read, sample);
  assert.deepEqual(await channel.readExact(2, { timeoutMs: 800 }), sample.subarray(0, 2));
  assert.deepEqual(raw.readCalls, [
    { length: 65536, ms: 30000, exact: false, signal: undefined },
    { length: 2, ms: 800, exact: true, signal: undefined },
  ]);
  assert.deepEqual(await channel.tryRead(0), new Uint8Array());
  await channel.clearReadBuffer();
  assert.equal(raw.clearCalls, 1);
  await channel.setCustomFlow({ initialCredits: 1, initialMtu: 20, parsePacket: () => ({ creditDelta: 1 }) });
  assert.deepEqual(raw.flow.parsePacket(sample), { creditDelta: 1 });
  await channel.setCustomFlow(null);
  assert.equal(raw.flow, null);
  channel.cancelWrites();
  assert.ok(raw.cancelled);
  assert.equal((await channel.netInfo()).remotePort, 9100);
  assert.deepEqual(await channel.readCharacteristic('ff02', { serviceUuid: 'ff00', timeoutMs: 55 }), sample);
  assert.deepEqual(raw.gattRead, { uuid: 'ff02', serviceUuid: 'ff00', timeoutMs: 55 });
  assert.equal((await channel.profileInfo()).writeUuid, 'ff02');
  assert.equal((await channel.mtu()).effectivePayload, 80);
  await channel.writable.close();
});

test('broadcast subscriptions have separate queues and close only once with the first terminal reason', async () => {
  const mock = installMock();
  const channel = await ALLBlue.openBle({ transport: 'ble', deviceId: 'B' });
  const raw = mock.opened[0].channel;
  const x = channel.watch({ queueCapacity: 1 }).getReader();
  const y = channel.watch().getReader();
  const packets = channel.watchPackets().getReader();
  const states = channel.watchState().getReader();
  const mtu = channel.watchMtu().getReader();
  assert.equal((await mtu.read()).value.attMtu, 123);
  assert.equal((await states.read()).value, 'connected');
  raw.dataObservers.forEach(s => { s.push(sample); s.push(new Uint8Array([5])); });
  const packet = { data: sample, kind: 'flowControl', characteristicUuid: 'ff03' };
  raw.packetObservers[0].push(packet);
  assert.deepEqual((await x.read()).value, sample);
  assert.deepEqual((await y.read()).value, sample);
  assert.deepEqual((await y.read()).value, new Uint8Array([5]));
  assert.equal((await packets.read()).value, packet);
  const pending = x.read();
  raw.cause = { kind: 3, status: -5, message: 'link lost' };
  const close = channel.close();
  assert.equal(channel.close(), close);
  await close;
  assert.equal((await pending).done, true);
  assert.equal((await states.read()).value, 'disconnected');
  assert.equal((await states.read()).done, true);
  assert.equal((await mtu.read()).done, true);
  assert.equal(raw.closeCalls, 1);
  assert.equal(raw.dataObservers.length + raw.stateObservers.length + raw.packetObservers.length + raw.mtuObservers.length, 0);
  assert.deepEqual(channel.disconnectReason, { kind: 'bluetoothLinkLost', status: -5, message: 'link lost' });
  await assert.rejects(channel.watch().getReader().read(), DisconnectedError);
});

test('open aborts promptly and closes a late native handle', async () => {
  const mock = installMock();
  const abort = new AbortController();
  const raw = new MockChannel();
  let resolveOpen;
  mock.open = (_endpoint, options) => {
    assert.equal(options.signal, abort.signal);
    return new Promise(resolve => { resolveOpen = resolve; });
  };
  const opening = ALLBlue.openClassic({ transport: 'classic', deviceId: 'C' }, { signal: abort.signal });
  await new Promise(resolve => setImmediate(resolve));
  abort.abort();
  await assert.rejects(opening, error => error.name === 'AbortError' && error.status === -11);
  resolveOpen(raw);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(raw.closeCalls, 1);
  assert.throws(() => { throw abort.signal.reason; }, { status: -11 });
});

test('napi subscription stops a registration that resolves after cancel', async () => {
  const { EventStream } = sdkModule('Stream');
  const { napiSubscription } = sdkModule('NapiSubscription');
  let ready;
  const stopped = [];
  const stream = new EventStream(sink => napiSubscription(sink,
    () => new Promise(resolve => { ready = resolve; }),
    async token => { stopped.push(token); }, error => error));
  await Promise.resolve();
  const first = stream.cancel();
  const second = stream.cancel();
  ready(42);
  await Promise.all([first, second]);
  assert.deepEqual(stopped, [42]);
});
