import assert from "node:assert/strict";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import { createServer } from "node:net";
import test from "node:test";
import { ALLBlue, CancelledError } from "@allbluex/node";

const host = "127.0.0.1";

async function tcpPair(t, options = {}) {
  const server = createServer().listen(0, host);
  t.after(() => server.close());
  await once(server, "listening");
  const accepted = once(server, "connection");
  const channel = await ALLBlue.open({
    transport: "net", protocol: "tcp", host, port: server.address().port, ...options,
  });
  const [peer] = await accepted;
  t.after(() => peer.destroy());
  return { channel, peer };
}

test("TCP watch-only continues beyond the pull buffer and EOF closes the observers", { timeout: 5000 }, async t => {
  const { channel, peer } = await tcpPair(t, { ringCapacity: 256 });
  await using retained = channel;
  const watched = channel.watch({ queueCapacity: 32 }).getReader();
  const states = channel.watchState().getReader();
  assert.equal(channel.disconnectReason, undefined);
  const payload = Buffer.from(Uint8Array.from({ length: 16384 }, (_, i) => i % 251));
  const chunks = [];
  let length = 0;
  peer.write(payload);
  while (length < payload.length) {
    const { value, done } = await watched.read();
    assert.equal(done, false);
    chunks.push(value);
    length += value.length;
  }
  assert.deepEqual(Buffer.concat(chunks), payload);
  peer.end();
  let terminals = 0;
  for (let event = await states.read(); !event.done; event = await states.read()) {
    if (event.value === "disconnected") {
      terminals++;
      assert.equal(channel.disconnectReason?.kind, "peerClosed");
    }
  }
  assert.equal(terminals, 1);
  assert.equal((await watched.read()).done, true);
  await channel.close();
  assert.equal(channel.disconnectReason?.kind, "peerClosed");
});

test("UDP submits one intact datagram before the report settles", { timeout: 5000 }, async t => {
  const peer = createSocket("udp4");
  t.after(() => peer.close());
  peer.bind(0, host);
  await once(peer, "listening");
  await using ch = await ALLBlue.open({
    transport: "net", protocol: "udp", remoteHost: host, remotePort: peer.address().port,
  });
  const datagram = once(peer, "message");
  const payload = Uint8Array.of(9, 0, 7);
  const order = [];
  const report = await ch.writeReport(payload, { onSubmitted: () => order.push("submitted") });
  order.push("report");
  assert.deepEqual(order, ["submitted", "report"]);
  assert.deepEqual((await datagram)[0], Buffer.from(payload));
  assert.deepEqual(report, {
    outcome: "success", confirmation: "osAccepted", confirmedBytes: 3, submittedUnknownBytes: 0,
    unsubmittedBytes: 0, observesSubmission: true,
  });
});

test("cancelWrites cuts off queued ordinary and reporting writes before dispatch", { timeout: 8000 }, async t => {
  const { channel, peer } = await tcpPair(t);
  await using retained = channel;
  const workers = Number(process.env.UV_THREADPOOL_SIZE || 4);
  const reads = Array.from({ length: workers }, () => channel.read(1, { timeoutMs: 4000 }));
  const stale = channel.writeReport(Uint8Array.of(0xff), { onSubmitted: () => assert.fail("stale write submitted") });
  const ordinary = assert.rejects(channel.write(Uint8Array.of(0xfe)), CancelledError);
  channel.cancelWrites();
  peer.write(Buffer.alloc(workers, 7));
  await Promise.all(reads);
  const cancelled = await stale;
  await ordinary;
  assert.equal(cancelled.outcome, "cancelled");
  assert.equal(cancelled.confirmedBytes, 0);
  assert.equal(cancelled.unsubmittedBytes, 1);
  assert.ok(cancelled.error instanceof CancelledError);
  const received = once(peer, "data");
  const report = await channel.writeReport(Uint8Array.of(1, 0, 2));
  assert.equal(report.outcome, "success");
  assert.deepEqual((await received)[0], Buffer.from([1, 0, 2]));
});
