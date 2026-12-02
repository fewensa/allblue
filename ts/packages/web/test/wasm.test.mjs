import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import test from "node:test";
import { createRequire } from "node:module";
import {
  DisconnectedError,
  PacketTooBigError,
  TimeoutError,
  WASM_ABI_VERSION,
  WebALLBlueChannel,
  configureWasm,
  loadWasmRuntime,
  resetWasmRuntime,
} from "../build/esm/index.js";

const WASM_PATH = resolve(
  import.meta.dirname,
  "../../../../rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm",
);

test("CommonJS loads the published WASM ABI", async () => {
  const require = createRequire(import.meta.url);
  const web = require("@allbluex/web");
  const runtime = await web.loadWasmRuntime(await readFile(WASM_PATH));
  assert.equal(web.WASM_ABI_VERSION, 1);
  assert.equal(runtime.exports.allblue_wasm_abi_version(), 1);
});

async function loadTestWasm() {
  const bytes = await readFile(WASM_PATH);
  resetWasmRuntime();
  configureWasm(bytes);
  return loadWasmRuntime();
}

test("allblue_wasm.wasm exposes ABI v1 and all 26 exports", async () => {
  const runtime = await loadTestWasm();
  assert.equal(runtime.exports.allblue_wasm_abi_version(), WASM_ABI_VERSION);
  const engine = runtime.createEngine(1024, "chunked");
  assert.equal(engine.state(), "connected");
  assert.equal(engine.bufferedLen(), 0);
  assert.equal(engine.droppedInboundBytes(), 0n);
  engine.free();
  assert.equal(engine.isFreed, true);
  assert.equal(engine.state(), "disconnected");
});

test("WasmChannelEngine Broadcast-Tee isolates Track A watchers from Track B", async () => {
  const runtime = await loadTestWasm();
  const engine = runtime.createEngine(128, "chunked");
  try {
    const w1 = engine.openWatcher(128);
    const w2 = engine.openWatcher(128);
    assert.ok(w1 > 0 && w2 > 0 && w1 !== w2);

    const sample = new Uint8Array([1, 2, 3, 4, 5, 6]);
    engine.pushInboundData(sample);
    assert.equal(engine.bufferedLen(), 6);
    assert.equal(engine.watcherBufferedLen(w1), 6);
    assert.equal(engine.watcherBufferedLen(w2), 6);

    // Clearing Track B must NEVER touch Track A watchers.
    engine.clearReadBuffer();
    assert.equal(engine.bufferedLen(), 0);
    assert.equal(engine.watcherBufferedLen(w1), 6);
    assert.equal(engine.watcherBufferedLen(w2), 6);

    assert.deepEqual(engine.watcherTryRead(w1, 16), sample);
    assert.deepEqual(engine.watcherTryRead(w2, 16), sample);
    engine.closeWatcher(w1);
    engine.closeWatcher(w2);
  } finally {
    engine.free();
  }
});

test("WebALLBlueChannel drives IVT FF03 credits, MTU slicing, refund, and Broadcast-Tee", async () => {
  const runtime = await loadTestWasm();
  const sent = [];
  let failNext = false;
  let cbs;

  const adapter = {
    initialMaxPacketSize: 512,
    defaultWriteMode: "ivt-ff03",
    async start(callbacks) {
      cbs = callbacks;
      // Instant FF03 MTU=182 ([0x02, 0xB6, 0x00]) + 2 credits ([0x01, 0x02]).
      callbacks.onFlowControl(new Uint8Array([0x02, 0xb6, 0x00]));
      callbacks.onFlowControl(new Uint8Array([0x01, 0x02]));
    },
    async sendPacket(slice) {
      if (failNext) {
        failNext = false;
        throw new Error("Transient radio error");
      }
      sent.push(new Uint8Array(slice));
      if (sent.length === 2) {
        // Replenish 2 credits asynchronously once initial 2 are consumed.
        queueMicrotask(() => cbs.onFlowControl(new Uint8Array([0x01, 0x02])));
      }
    },
    async close() {},
  };

  const ch = await WebALLBlueChannel.create(adapter, { runtime });
  assert.equal(ch.maxPacketSize, 182);

  // Verify credit refund when transport fails before transmitting.
  failNext = true;
  await assert.rejects(() => ch.write(new Uint8Array(10)), /Transient radio error/);

  // Write 500 bytes -> should slice into 182 + 182 + 136 bytes.
  const payload = new Uint8Array(500);
  for (let i = 0; i < payload.length; i++) payload[i] = i & 0xff;
  await ch.write(payload);
  assert.deepEqual(
    sent.map(s => s.length),
    [182, 182, 136],
  );

  // Verify single-packet oversized rejection.
  await assert.rejects(
    () => ch.write(new Uint8Array(183), { mode: "single-packet" }),
    PacketTooBigError,
  );

  // Verify Broadcast-Tee: watch() vs clearReadBuffer() + readExact().
  const watchChunks = [];
  const watchAc = new AbortController();
  const watchReader = ch.watch({ signal: watchAc.signal }).getReader();
  const pump = (async () => {
    try {
      for (;;) {
        const { value, done } = await watchReader.read();
        if (done) break;
        watchChunks.push(value);
      }
    } catch {
      // Expected abort.
    }
  })();

  cbs.onData(new Uint8Array([0xaa, 0xbb]));
  await ch.clearReadBuffer();
  cbs.onData(new Uint8Array([0x10, 0x20, 0x30, 0x40]));

  const exact = await ch.readExact(4, { timeoutMs: 1000 });
  assert.deepEqual(exact, new Uint8Array([0x10, 0x20, 0x30, 0x40]));

  watchAc.abort();
  await pump;
  const watched = new Uint8Array(watchChunks.reduce((n, c) => n + c.length, 0));
  let pos = 0;
  for (const c of watchChunks) {
    watched.set(c, pos);
    pos += c.length;
  }
  assert.deepEqual(watched, new Uint8Array([0xaa, 0xbb, 0x10, 0x20, 0x30, 0x40]));

  await assert.rejects(() => ch.read(4, { timeoutMs: 25 }), TimeoutError);
  await ch.close();
  assert.equal(ch.state, "disconnected");
  await assert.rejects(() => ch.read(1, { timeoutMs: 50 }), DisconnectedError);
});

test("WebALLBlueChannel supports CustomFlow (1000) dynamic credits and MTU", async () => {
  const runtime = await loadTestWasm();
  const sent = [];
  let cbs;

  const adapter = {
    initialMaxPacketSize: 64,
    defaultWriteMode: "custom-flow",
    async start(callbacks) {
      cbs = callbacks;
    },
    async sendPacket(slice) {
      sent.push(new Uint8Array(slice));
      if (sent.length === 1) {
        // Custom frame [0xAA, +2 credits, MTU=32 BE]
        queueMicrotask(() => cbs.onFlowControl(new Uint8Array([0xaa, 0x02, 0x00, 0x20])));
      }
    },
    async close() {},
  };

  const ch = await WebALLBlueChannel.create(adapter, {
    runtime,
    customFlow: {
      initialCredits: 1,
      initialMtu: 24,
      parsePacket(packet) {
        if (packet.length >= 4 && packet[0] === 0xaa) {
          return { creditDelta: packet[1], newMtu: (packet[2] << 8) | packet[3] };
        }
        return {};
      },
    },
  });

  await ch.write(new Uint8Array(70));
  assert.deepEqual(
    sent.map(s => s.length),
    [24, 32, 14],
  );
  assert.equal(ch.maxPacketSize, 32);
  await assert.rejects(ch.setCustomFlow(null, { signal: AbortSignal.abort() }), { name: "AbortError" });
  cbs.onFlowControl(Uint8Array.of(0xaa, 1, 0, 40));
  assert.equal(ch.maxPacketSize, 40);
  await ch.setCustomFlow(null);
  cbs.onFlowControl(Uint8Array.of(0xaa, 1, 0, 48));
  assert.equal(ch.maxPacketSize, 40);
  await ch.close();
});
