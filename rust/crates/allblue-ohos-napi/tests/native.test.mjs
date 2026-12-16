import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { createServer } from 'node:net';
import { once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';

const require = createRequire(import.meta.url);
const native = require(process.env.ALLBLUE_NAPI_TEST_ADDON);
const bytes = (...values) => Uint8Array.from(values);

test('rejects invalid handles and unsupported platform operations with canonical status', async () => {
  assert.throws(() => native.channelSnapshot(99999), { status: -5 });
  assert.throws(() => native.invoke('open', { endpoint: { kind: 1, deviceId: 'hi\0there' } }), { status: -1 });
  await assert.rejects(native.invoke('wifiConnect', {}), { status: -7 });
  const result = await native.invoke('hidIsDiscovering', {});
  assert.equal(typeof result, 'boolean');
});

test('loopback preserves typed-array offsets, acknowledged writes and state snapshots', async () => {
  const { handle, state, maxPacketSize } = await native.invoke('openLoopback', {});
  assert.equal(state, 1);
  assert.equal(maxPacketSize, 64);
  try {
    assert.equal(native.channelSnapshot(handle).state, 1);
    const input = bytes(255, 0, 128, 9);
    const report = await native.invoke('writeReport', { handle, data: input.subarray(1, 3) });
    assert.equal(report.status, 0);
    assert.equal(report.confirmedBytes, 2);
    assert.deepEqual(await native.invoke('readExact', { handle, length: 2, timeoutMs: 200 }), bytes(0, 128));
    native.cancelWrites(handle);
    assert.equal(await native.invoke('write', { handle, data: bytes(33) }), 1);
    assert.deepEqual(await native.invoke('read', { handle, length: 8, timeoutMs: 200 }), bytes(33));
  } finally {
    const snapshot = await native.invoke('close', { handle });
    assert.equal(snapshot.state, 3);
    assert.throws(() => native.channelSnapshot(handle), { status: -5 });
  }
});

test('HID loopback and open controls use HID handles and preserve report IDs', async () => {
  const control = await native.invoke('hidCreateOpenControl', { maxAttempts: 2, delayMs: 1, timeoutMs: 1000 });
  native.cancelOpen(control);
  try {
    await assert.rejects(native.invoke('hidOpen', { id: 'no-such-hid', openControl: control }), { status: -11 });
  } finally {
    await native.invoke('hidCloseOpenControl', { handle: control });
  }

  const handle = await native.invoke('hidOpenLoopback', {});
  try {
    native.cancelWrites(handle);
    const data = bytes(0, 0xff, 0);
    const write = await native.invoke('hidWriteReport', { handle, reportId: 7, data });
    assert.equal(write.reportId, 7);
    assert.equal(write.confirmedBytes, data.length);
    assert.deepEqual(await native.invoke('hidRead', { handle, length: 64, timeoutMs: 200 }), { reportId: 7, data });
  } finally {
    await native.invoke('hidClose', { handle });
  }
});

test('native subscriptions deliver copied packets and close wakes a saturated read pool', async () => {
  const { handle } = await native.invoke('openLoopback', {});
  let resolvePacket;
  const packet = new Promise((resolve) => { resolvePacket = resolve; });
  const subscription = await native.subscribe('watch', { handle }, (event) => {
    if (event.kind === 'data') resolvePacket(event.value.data);
  });
  assert.equal(await native.invoke('write', { handle, data: bytes(4, 5) }), 2);
  assert.deepEqual(await Promise.race([packet, delay(1000, null, { ref: false })]), bytes(4, 5));
  await native.unsubscribe(subscription);
  const pending = Array.from({ length: 8 }, () => native.invoke('readExact', { handle, length: 32, timeoutMs: 5000 }));
  const settled = Promise.allSettled(pending);
  const snapshot = await Promise.race([native.invoke('close', { handle }), delay(2000, null, { ref: false })]);
  assert.equal(snapshot?.state, 3);
  assert.ok((await settled).every((item) => item.status === 'rejected' && item.reason.status === -5));
});


test('network interfaces and TCP discovery marshal typed data off the event thread', async () => {
  const interfaces = await native.invoke('netInterfaces', {});
  assert.ok(Array.isArray(interfaces));
  const server = createServer((socket) => socket.end());
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  let stream;
  try {
    let finish;
    const event = new Promise((resolve) => { finish = resolve; });
    const port = server.address().port;
    stream = await native.subscribe('discoverNet', {
      net: { bind: { localIp: '127.0.0.1' }, tcpCandidates: [{ host: '127.0.0.1', port }] },
    }, (item) => { if (item.kind !== 'end') finish(item); });
    const found = await Promise.race([event, delay(2000, null, { ref: false })]);
    assert.equal(found?.kind, 'data');
    assert.equal(found.value.host, '127.0.0.1');
    assert.equal(found.value.port, port);
    assert.equal(found.value.protocol, 0);
    assert.deepEqual(found.value.txtRecords, []);
  } finally {
    if (stream) await native.unsubscribe(stream);
    await new Promise((resolve) => server.close(resolve));
  }
});

test('TCP write submission is delivered once before its write report resolves', async () => {
  const server = createServer((socket) => socket.resume());
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  let handle;
  let submissions = 0;
  try {
    ({ handle } = await native.invoke('open', {
      endpoint: { kind: 5, host: '127.0.0.1', port: server.address().port },
    }));
    for (let i = 0; i < 32; i++) {
      const report = await native.invoke('writeReport', {
        handle, data: bytes(i), onSubmitted: () => { submissions++; },
      });
      assert.equal(report.observesSubmission, true);
      assert.equal(report.status, 0);
      assert.equal(submissions, i + 1);
    }
    await delay(15);
    assert.equal(submissions, 32);
  } finally {
    if (handle) await native.invoke('close', { handle });
    await new Promise((resolve) => server.close(resolve));
  }
});

test('terminating an environment wakes its outstanding native read', { timeout: 5000 }, async () => {
  const { Worker } = await import('node:worker_threads');
  const worker = new Worker(`
    const { parentPort, workerData } = require('node:worker_threads');
    const native = require(workerData);
    (async () => {
      const { handle } = await native.invoke('openLoopback', {});
      native.invoke('readExact', { handle, length: 1, timeoutMs: 120000 }).catch(() => {});
      parentPort.postMessage('queued');
    })();
  `, { eval: true, workerData: process.env.ALLBLUE_NAPI_TEST_ADDON });
  await once(worker, 'message');
  const result = await worker.terminate();
  assert.equal(typeof result, 'number');
});

test('BLE unsubscribe wakes an idle native reader', { timeout: 5000 }, async () => {
  const snapshot = Promise.withResolvers();
  const subscription = await native.subscribe('watchBleAdapterState', {}, event => snapshot.resolve(event));
  try {
    assert.equal((await snapshot.promise).kind, 'data');
  } finally {
    await native.unsubscribe(subscription);
  }
});
