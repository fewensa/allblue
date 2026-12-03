import { CancelledError } from "@allbluex/core";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { setTimeout as delay } from "node:timers/promises";
import test from "node:test";
import { ALLBlue, ALLBlueError, DisconnectedError, PacketTooBigError, TimeoutError,
  bleProfiles, openCustomLoopback, writeModes } from "@allbluex/node";

test("ESM and CommonJS consumers share error classes and ABI codes", () => {
  const require = createRequire(import.meta.url);
  assert.equal(ALLBlueError, require("@allbluex/core").ALLBlueError);
  assert.equal(ALLBlue, require("@allbluex/node").ALLBlue);
  assert.deepEqual(Object.values(writeModes), [0, 1, 2, 3, 1000]);
  assert.deepEqual(Object.values(bleProfiles), [0, 1, 2, 1000]);
});

test("loopback read, tryRead, writable, timeout and packet errors", async () => {
  await using ch = await openCustomLoopback();
  assert.equal(ch.state, "connected");
  assert.equal(ch.maxPacketSize, 64);
  const writer = ch.writable.getWriter();
  await writer.write(Uint8Array.of(9, 8, 7));
  writer.releaseLock();
  assert.deepEqual(await ch.read(2), Uint8Array.of(9, 8));
  assert.deepEqual(await ch.tryRead(), Uint8Array.of(7));
  assert.equal((await ch.tryRead()).length, 0);
  await assert.rejects(ch.readExact(1, { timeoutMs: 8 }), TimeoutError);
  await assert.rejects(ch.write(new Uint8Array(65), { mode: "single-packet" }), PacketTooBigError);
  const data = Uint8Array.of(12, 13);
  const written = ch.write(data);
  structuredClone(data.buffer, { transfer: [data.buffer] });
  await written;
  assert.deepEqual(await ch.readExact(2), Uint8Array.of(12, 13));
});

test("two watchers receive both writes while clear affects only the reader", async () => {
  await using ch = await openCustomLoopback();
  const a = ch.watch().getReader();
  const b = ch.watch({ queueCapacity: 8 }).getReader();
  const first = Uint8Array.of(1, 2);
  const second = Uint8Array.from({ length: 64 }, (_, i) => i);
  await ch.write(first, { mode: "single-packet" });
  await ch.clearReadBuffer();
  await ch.write(second);
  assert.deepEqual(await ch.readExact(64), second);
  for (const reader of [a, b]) {
    assert.deepEqual((await reader.read()).value, first);
    assert.deepEqual((await reader.read()).value, second);
    await reader.cancel();
  }
});

test("packet watchers preserve consecutive writes and leave the byte reader independent", async () => {
  await using ch = await openCustomLoopback();
  const packets = ch.watchPackets().getReader();
  for (const bytes of [[1, 2], [3, 4, 5]]) await ch.write(Uint8Array.from(bytes));
  for (const data of [[1, 2], [3, 4, 5]]) {
    assert.deepEqual((await packets.read()).value, { data: Uint8Array.from(data), kind: "data" });
    assert.deepEqual((await packets.read()).value, { data: Uint8Array.of(1, 1), kind: "flowControl" });
  }
  assert.deepEqual(await ch.readExact(5), Uint8Array.of(1, 2, 3, 4, 5));
  await packets.cancel();
});

test("clearing custom flow releases the parser and preserves the channel", async () => {
  await using ch = await openCustomLoopback();
  let calls = 0;
  await ch.setCustomFlow({ initialCredits: 1, parsePacket() {
    ++calls;
    return {};
  } });
  await assert.rejects(ch.setCustomFlow(null, { signal: AbortSignal.abort() }), { name: "AbortError" });
  await ch.write(Uint8Array.of(1));
  assert.equal(calls, 1);
  await ch.setCustomFlow(null);
  await ch.write(Uint8Array.of(2));
  assert.equal(calls, 1);
  assert.deepEqual(await ch.readExact(2), Uint8Array.of(1, 2));
});

test("512 KiB chunked transfer, IVT credits and custom parser rendezvous", async () => {
  await using ch = await openCustomLoopback();
  const payload = Uint8Array.from({ length: 512 * 1024 }, (_, i) => i % 251);
  await ch.write(payload, { mode: "chunked" });
  assert.deepEqual(await ch.readExact(payload.length), payload);
  const frame = new Uint8Array(192).fill(8);
  await ch.write(frame, { mode: "ivt-ff03" });
  assert.deepEqual(await ch.readExact(192), frame);
  let parsed = 0;
  await ch.setCustomFlow({ initialCredits: 1, initialMtu: 8, parsePacket(packet) {
    assert.deepEqual(packet, Uint8Array.of(1, 1));
    ++parsed;
    return { creditDelta: 1, newMtu: 8 };
  } });
  let ticks = 0;
  const clock = setInterval(() => ++ticks, 1);
  try {
    await ch.write(payload.subarray(0, 8192), { mode: "custom-flow" });
    assert.equal(parsed, 1024);
    assert.ok(ticks > 0, "main thread progressed during the write");
    assert.deepEqual(await ch.readExact(8192), payload.subarray(0, 8192));
  } finally { clearInterval(clock); }
  await ch.setCustomFlow({ initialCredits: 1, parsePacket: () => ({}) });
});

test("abort stops watching without closing the channel; close delivers the terminal state", async () => {
  const ch = await openCustomLoopback();
  const stop = new AbortController();
  const reader = ch.watch({ signal: stop.signal }).getReader();
  const state = ch.watchState().getReader();
  const pending = reader.read();
  stop.abort();
  assert.equal((await pending).done, true);
  assert.equal(ch.state, "connected");
  const values = [];
  const drained = (async () => {
    for (;;) {
      const result = await state.read();
      if (result.done) return;
      values.push(result.value);
    }
  })();
  await Promise.all([ch.close(), ch.close(), drained]);
  assert.equal(values.at(-1), "disconnected");
  await assert.rejects(ch.write(Uint8Array.of(1)), DisconnectedError);
});

test("aborting pending native I/O wakes the reader; await using disposes", async () => {
  let disposed;
  {
    await using ch = await openCustomLoopback();
    disposed = ch;
    const stop = new AbortController();
    const read = ch.read(10, { timeoutMs: 5000, signal: stop.signal });
    await delay(5);
    stop.abort();
    await assert.rejects(read, { name: "AbortError" });
  }
  assert.equal(disposed.state, "disconnected");
  await assert.rejects(ALLBlue.open({ transport: "serial" }, { signal: AbortSignal.abort() }),
    { name: "AbortError" });
});

test("serial snapshot, discovery cancellation and abort", async () => {
  assert.deepEqual(await ALLBlue.devices({ transport: "serial", filter: () => false }), []);
  for (const d of await ALLBlue.devices({ transport: "serial" })) {
    assert.equal(d.toEndpoint().transport, "serial");
    assert.equal(d.toEndpoint().path, d.detail.path);
  }
  const stop = new AbortController();
  const reader = ALLBlue.discover({ transport: "serial", filter: () => false, signal: stop.signal }).getReader();
  const pending = reader.read();
  await delay(25);
  stop.abort();
  assert.equal((await pending).done, true);
  await ALLBlue.discover({ transport: "serial" }).cancel();
});

test("close interrupts reads even when every worker is waiting for data", async () => {
  const ch = await openCustomLoopback();
  const reads = Array.from({ length: 16 }, () =>
    assert.rejects(ch.readExact(1, { timeoutMs: 2000 }), DisconnectedError));
  await delay(10);
  await ch.close();
  await Promise.all(reads);
});

test("a parser can request its own replacement without blocking either thread", async () => {
  await using ch = await openCustomLoopback();
  let replacement;
  let oldCalls = 0, newCalls = 0;
  await ch.setCustomFlow({
    initialCredits: 1,
    parsePacket() {
      ++oldCalls;
      replacement = ch.setCustomFlow({ initialCredits: 1, parsePacket() {
        ++newCalls;
        return { creditDelta: 1 };
      } });
      return { creditDelta: 1 };
    },
  });
  await ch.write(Uint8Array.of(1), { mode: "custom-flow" });
  await replacement;
  await ch.write(Uint8Array.of(2), { mode: "custom-flow" });
  assert.deepEqual([oldCalls, newCalls], [1, 1]);
});

test("repeated GC, close and cancellation while callbacks are queued", async () => {
  for (let i = 0; i < 80; ++i) {
    const ch = await openCustomLoopback();
    const reader = ch.watch().getReader();
    const write = ch.write(new Uint8Array(8192));
    await reader.read();
    await Promise.all([reader.cancel(), ch.close(), write.catch(error => {
      assert.ok(error instanceof DisconnectedError);
    })]);
    if (i % 8 === 0) global.gc();
  }
  for (let i = 0; i < 20; ++i) await openCustomLoopback();
  global.gc();
  await delay(20);
});

test("aborting a pending exact read preserves subsequent channel I/O", async () => {
  await using ch = await openCustomLoopback();
  const controller = new AbortController();
  const pending = ch.readExact(2, { signal: controller.signal, timeoutMs: 2000 });
  await delay(30);
  controller.abort();
  await assert.rejects(pending, error => error instanceof CancelledError && error.code === -11 && error.cause === controller.signal.reason);
  await ch.write(Uint8Array.of(42));
  assert.deepEqual(await ch.readExact(1), Uint8Array.of(42));
});
