import test from "node:test";
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:net";
import { ALLBlue, InvalidArgumentError, TimeoutError } from "@allbluex/node";

async function unusedPort() {
  const reserve = createServer();
  reserve.listen(0, "127.0.0.1");
  await once(reserve, "listening");
  const port = reserve.address().port;
  await new Promise(resolve => reserve.close(resolve));
  return port;
}

test("Node reuses a refused native target when its TCP service becomes ready", async t => {
  const port = await unusedPort(), endpoint = { transport: "net", protocol: "tcp", host: "127.0.0.1", port };
  await assert.rejects(ALLBlue.open(endpoint), /refused/i);
  const peer = createServer(socket => socket.end());
  t.after(() => peer.close());
  const pending = ALLBlue.open(endpoint, { retry: { maxAttempts: 10, delayMs: 25, timeoutMs: 2000 } });
  await new Promise(resolve => setTimeout(resolve, 50));
  peer.listen(port, "127.0.0.1");
  const ch = await pending;
  await ch.close();
});

test("Node cancels the native retry wait and enforces the total timeout", async () => {
  const endpoint = { transport: "net", protocol: "tcp", host: "127.0.0.1", port: await unusedPort() };
  const retry = { maxAttempts: 3, delayMs: 10000, timeoutMs: 20000 };
  const controller = new AbortController();
  const open = ALLBlue.open(endpoint, { retry, signal: controller.signal });
  setTimeout(() => controller.abort(), 20);
  await assert.rejects(open, { name: "AbortError" });
  await assert.rejects(ALLBlue.open(endpoint, { retry: { ...retry, timeoutMs: 25 } }), TimeoutError);
  await assert.rejects(ALLBlue.open(endpoint, { retry: { ...retry, maxAttempts: -1 } }), InvalidArgumentError);
});

test("Node serial discovery has current-first state and stays active until the last consumer stops", async () => {
  const state = ALLBlue.watchDiscoveryState("serial").getReader();
  assert.equal((await state.read()).value, false);
  await ALLBlue.devices({ transport: "serial" });
  assert.equal(await ALLBlue.isDiscovering("all"), false);
  const first = ALLBlue.discover({ transport: "serial", filter: () => false }).getReader();
  assert.equal((await state.read()).value, true);
  const second = ALLBlue.discover({ transport: "serial", filter: () => false }).getReader();
  // Loading and registering the second caller are asynchronous in Node.
  await new Promise(resolve => setImmediate(resolve));
  await first.cancel();
  assert.equal(await ALLBlue.isDiscovering("serial"), true);
  await second.cancel();
  assert.equal((await state.read()).value, false);
  await state.cancel();
  const aborted = AbortSignal.abort();
  const reader = ALLBlue.watchDiscoveryState("serial", { signal: aborted }).getReader();
  assert.equal((await reader.read()).done, true);
});

test("Node interactive discovery starts the native lease and closes it on cancellation",
  { skip: process.platform !== "linux" }, async t => {
    const state = ALLBlue.watchDiscoveryState("serial").getReader();
    t.after(() => state.cancel());
    assert.equal((await state.read()).value, false);

    const reader = ALLBlue.discover({ transport: "serial", interactive: true }).getReader();
    t.after(() => reader.cancel());
    assert.equal((await state.read()).value, true);
    await reader.cancel();
    assert.equal((await state.read()).value, false);

    const cancelled = ALLBlue.discover({ transport: "serial", interactive: true }).getReader();
    await cancelled.cancel();
    assert.equal(await ALLBlue.isDiscovering("serial"), false);
  });
