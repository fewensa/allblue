import assert from "node:assert/strict";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { ALLBlue, InvalidArgumentError } from "@allbluex/node";

const host = "127.0.0.1";

async function peer(t) {
  const socket = createSocket("udp4");
  socket.bind(0, host);
  await once(socket, "listening");
  t.after(() => socket.close());
  return socket;
}

test("bound discovery stops delayed probes after the first accepted reply", { timeout: 5000 }, async t => {
  const bind = (await ALLBlue.net.interfaces()).find(row => row.localIp === host);
  assert.equal(bind?.kind, "loopback");
  assert.ok(bind.interfaceIndex > 0);
  assert.ok(bind.prefixLen > 0 && bind.prefixLen <= 32);

  const peers = await Promise.all([peer(t), peer(t), peer(t)]);
  const abort = new AbortController();
  t.after(() => abort.abort());
  for (const [i, reply] of ["wrong", "valid"].entries()) {
    peers[i].once("message", (_, from) => peers[i].send(reply, from.port, from.address));
  }
  let delayed = false;
  peers[2].once("message", () => { delayed = true; });

  const replies = [];
  const reader = ALLBlue.discover({
    transport: "net",
    interactive: true,
    signal: abort.signal,
    net: {
      bind,
      stopUdpOnFirstMatch: true,
      udpProbes: peers.map((socket, i) => ({
        target: { kind: "hostSweep", cidr: host + "/32", maxHosts: 1 },
        port: socket.address().port,
        payload: Buffer.from("query"),
        startAfterMs: [0, 100, 800][i],
        intervalMs: 100,
      })),
    },
    filter: device => {
      const reply = Buffer.from(device.detail.rawProbeResponse).toString();
      replies.push(reply);
      return reply === "valid";
    },
  }).getReader();

  const { value } = await reader.read();
  assert.equal(value?.detail.port, peers[1].address().port);
  assert.deepEqual(replies, ["wrong", "valid"]);
  assert.equal((await reader.read()).done, true);
  await delay(850);
  assert.equal(delayed, false);
});

test("discovery rejects when the native UDP backend reports an error", {
  skip: process.platform !== "linux",
  timeout: 3000,
}, async () => {
  const payload = Uint8Array.of(42);
  const reader = ALLBlue.discover({
    net: { bind: { localIp: host }, udpProbes: [{ target: host, port: 0, payload }] },
  }).getReader();
  await assert.rejects(reader.read(), InvalidArgumentError);
});
