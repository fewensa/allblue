import { BusyError } from "@allbluex/core";
import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { createMiniAppALLBlue, DisconnectedError, NotFoundError, PacketTooBigError,
  TimeoutError, UnsupportedError } from "../build/index.mjs";
import { fixture, full, ivt, tick } from "./host.mjs";

const endpoint = { transport: "ble", deviceId: "printer" };
const open = (f, options = {}) => createMiniAppALLBlue({ api: f.api }).open({ ...endpoint, ...options });

test("MiniApp targets a writable characteristic and reports host progress through a cutoff", { timeout: 5000 }, async t => {
  const f = fixture({ profiles: { FF00: { ...ivt, FF04: { write: true } } } });
  const ch = await open(f, { overrideChunkSize: 2 });
  t.after(() => ch.close());
  const started = Promise.withResolvers();
  const release = Promise.withResolvers();
  f.handlers.writeBLECharacteristicValue = options => {
    if (f.named("writeBLECharacteristicValue").length === 2) {
      started.resolve();
      return release.promise.then(() => options.success({}));
    }
    options.success({});
  };
  const options = { characteristicUuid: "FF04", withResponse: true, mode: "chunked",
    onSubmitted: () => assert.fail("Host does not observe a separate submission milestone") };
  const old = ch.writeReport(Uint8Array.of(1, 2, 3, 4, 5), options);
  await started.promise;
  const queued = ch.writeReport(Uint8Array.of(99), options);
  ch.cancelWrites();
  assert.equal((await queued).unsubmittedBytes, 1);
  release.resolve();
  const report = await old;
  assert.equal(report.outcome, "cancelled");
  assert.equal(report.confirmation, "driverAccepted");
  assert.equal(report.confirmedBytes, 4);
  assert.equal(report.unsubmittedBytes, 1);
  assert.equal((await ch.writeReport(Uint8Array.of(6), options)).outcome, "success");
  assert.deepEqual(f.named("writeBLECharacteristicValue").map(call => [
    call.characteristicId, call.writeType, [...new Uint8Array(call.value)],
  ]), [["FF04", "write", [1, 2]], ["FF04", "write", [3, 4]], ["FF04", "write", [6]]]);
});

test("shared listeners isolate devices, services, characteristics and detach on last disconnect", async () => {
  const f = fixture();
  const a = await open(f);
  const b = await open(f, { deviceId: "other" });
  for (const event of ["BLECharacteristicValueChange", "BLEConnectionStateChange"]) {
    assert.equal(f.listeners.get(event).size, 1);
  }
  const tap = a.watch().getReader();
  const states = a.watchState().getReader();
  f.packet("FF01", [99], "other");
  f.packet("FF01", [98], "printer", "FFF0");
  f.packet("FF02", [97]);
  f.packet(full("FF01"), [1, 2], "printer", full("FF00"));
  assert.deepEqual(await a.tryRead(1), Uint8Array.of(1));
  await a.clearReadBuffer();
  const frame = a.readExact(3);
  f.packet("FF01", [3]);
  await tick();
  f.packet("FF01", [4, 5]);
  assert.deepEqual(await frame, Uint8Array.of(3, 4, 5));
  assert.deepEqual((await tap.read()).value, Uint8Array.of(1, 2));
  assert.deepEqual((await tap.read()).value, Uint8Array.of(3));
  assert.deepEqual(await b.tryRead(), Uint8Array.of(99));
  await a.close();
  for (const state of ["connected", "disconnecting", "disconnected"]) assert.equal((await states.read()).value, state);
  assert.equal((await states.read()).done, true);
  assert.equal(f.listeners.get("BLECharacteristicValueChange").size, 1);
  const pending = b.readExact(1);
  f.emit("BLEConnectionStateChange", { deviceId: "other", connected: false });
  await assert.rejects(pending, DisconnectedError);
  assert.equal(f.listeners.get("BLECharacteristicValueChange").size, 0);
  assert.equal(f.listeners.get("BLEConnectionStateChange").size, 0);
});

test("FSC combined and write-only, auto generic read request and graceful no-match cleanup", async () => {
  for (const [id, props] of [["FFF3", { write: true, notify: true }], ["FFF2", { write: true }]]) {
    const f = fixture({ profiles: { FFF0: { [id]: props } } });
    const ch = await open(f, { profile: "fsc-uart" });
    await ch.write(Uint8Array.of(1));
    assert.equal(f.named("writeBLECharacteristicValue")[0].characteristicId, id);
    assert.equal(f.named("notifyBLECharacteristicValueChange").length, props.notify ? 1 : 0);
    await ch.close();
  }
  const f = fixture({ profiles: { FF00: { FF01: { notify: true } }, "1234": { "1235": { write: true, read: true } } } });
  f.handlers.readBLECharacteristicValue = o => {
    f.packet("1235", [9], o.deviceId, o.serviceId);
    o.success({});
  };
  const ch = await open(f);
  assert.deepEqual(await ch.readExact(2), Uint8Array.of(9, 9));
  await ch.close();
  const bad = fixture({ profiles: { "1234": { "1235": { read: true } } } });
  await assert.rejects(open(bad), NotFoundError);
  assert.equal(bad.named("closeBLEConnection").length, 1);
});

test("custom property fallback, live flow replacement, cancellation and MTU negotiation failure", async () => {
  const f = fixture({ platform: "android", profiles: { "1234": {
    "1235": { write: true }, "1236": { indicate: true }, "1237": { notify: true },
  } } });
  f.handlers.setBLEMTU = o => o.fail({ errCode: 10008 });
  const ch = await open(f, { profile: "custom", serviceUuid: "1234", flowUuid: "1237", writeMode: "custom-flow" });
  assert.equal(ch.maxPacketSize, 20);
  assert.deepEqual(f.named("notifyBLECharacteristicValueChange").map(c => c.characteristicId), ["1237", "1236"]);
  const flow = { initialCredits: 0, initialMtu: 2, parsePacket: p => ({ creditDelta: p[0], newMtu: p[1] }) };
  await ch.setCustomFlow(flow);
  const job = ch.write(new Uint8Array(5));
  await tick();
  assert.equal(f.named("writeBLECharacteristicValue").length, 0);
  f.packet("1237", [2, 3], "printer", "1234");
  await job;
  assert.deepEqual(f.named("writeBLECharacteristicValue").map(c => c.value.byteLength), [3, 2]);
  const pending = ch.write(Uint8Array.of(0));
  await tick();
  await ch.setCustomFlow(null);
  await assert.rejects(pending, UnsupportedError);
  await ch.setCustomFlow(flow);
  const abort = new AbortController();
  const stalled = ch.write(Uint8Array.of(1), { signal: abort.signal });
  abort.abort();
  await assert.rejects(stalled, { name: "AbortError" });
  await ch.close();
});

test("bounded ring drops oldest bytes, deadlines and AbortSignal detach readers", async () => {
  const f = fixture();
  const ch = await open(f, { ringCapacity: 3 });
  f.packet("FF01", [1, 2]);
  assert.deepEqual(await ch.tryRead(1), Uint8Array.of(1));
  f.packet("FF01", [3, 4, 5, 6]);
  assert.deepEqual(await ch.read(3), Uint8Array.of(4, 5, 6));
  await assert.rejects(ch.readExact(1, { timeoutMs: 5 }), TimeoutError);
  const abort = new AbortController();
  const read = ch.read(1, { signal: abort.signal });
  abort.abort();
  await assert.rejects(read, { name: "AbortError" });
  await assert.rejects(ch.write(new Uint8Array(21), { mode: "single-packet" }), PacketTooBigError);
  await ch.close();
});

test("JSCore reader, writer and iteration work without stream constructors", async t => {
  const previous = [globalThis.ReadableStream, globalThis.WritableStream];
  globalThis.ReadableStream = globalThis.WritableStream = undefined;
  t.after(() => { [globalThis.ReadableStream, globalThis.WritableStream] = previous; });
  const f = fixture();
  const ch = await open(f, { writeMode: "chunked" });
  const stream = ch.watch();
  const reader = stream.getReader();
  const pending = reader.read();
  f.packet("FF01", [7]);
  assert.deepEqual((await pending).value, Uint8Array.of(7));
  reader.releaseLock();
  f.packet("FF01", [8]);
  for await (const data of stream) { assert.deepEqual(data, Uint8Array.of(8)); break; }
  const writer = ch.writable.getWriter();
  await writer.write(Uint8Array.of(4));
  await writer.close();
  assert.equal(ch.state, "disconnected");
});

test("umbrella miniapp resolves independently in CommonJS and ESM", () => {
  const base = new URL("../../allblue/package.json", import.meta.url);
  const require = createRequire(base);
  assert.equal(require("allbluex/miniapp").MiniAppBleChannel, require("@allbluex/miniapp").MiniAppBleChannel);
  assert.ok(!Object.keys(require.cache).some(path => /packages\/(node|web)\/build/.test(path)));
  execFileSync(process.execPath, ["--input-type=module", "-e",
    'import { ALLBlue as a } from "allbluex/miniapp"; import { ALLBlue as b } from "@allbluex/miniapp"; if (a !== b) process.exit(1);'],
    { cwd: new URL(".", base) });
});

test("Android MTU event during negotiation wins over requested MTU", async () => {
  const f = fixture({ platform: "android" });
  f.handlers.setBLEMTU = o => {
    f.emit("BLEMTUChange", { deviceId: o.deviceId, mtu: 67 });
    o.success({ errMsg: "setBLEMTU:ok" });
  };
  const ch = await open(f);
  assert.equal(ch.maxPacketSize, 64);
  await ch.close();
});

test("socket drivers remain disposable on hosts without Symbol.asyncDispose", () => {
  execFileSync(process.execPath, ["-e", `
    const native = Symbol;
    globalThis.Symbol = Object.setPrototypeOf(description => native(description), native);
    Object.defineProperty(Symbol, "asyncDispose", { value: undefined });
    const { MiniAppTcpDriver, MiniAppUdpDriver } = require("./build/index.js");
    const dispose = Symbol.for("Symbol.asyncDispose");
    for (const driver of [MiniAppTcpDriver, MiniAppUdpDriver]) {
      if (typeof driver.prototype[dispose] !== "function") throw Error("Missing socket disposal");
    }
  `], { cwd: new URL("../", import.meta.url) });
});

test("a typed BLE host write failure keeps its SDK status and identity", async () => {
  const f = fixture();
  const channel = await open(f, { writeMode: "chunked" });
  try {
    const error = new BusyError("Peripheral busy");
    f.handlers.writeBLECharacteristicValue = options => options.fail(error);
    await assert.rejects(channel.write(Uint8Array.of(1)), actual => actual === error);
  } finally { await channel.close(); }
});

test("iOS honors the configured chunk size for chunked and single-packet writes", async t => {
  const f = fixture();
  const channel = await open(f, { overrideChunkSize: 183, writeMode: "chunked" });
  t.after(() => channel.close());
  assert.equal(channel.maxPacketSize, 183);
  const bytes = Uint8Array.from({ length: 184 }, (_, i) => i);
  await channel.write(bytes);
  await channel.write(bytes.subarray(1), { mode: "single-packet" });
  await assert.rejects(channel.write(bytes, { mode: "single-packet" }), PacketTooBigError);
  const writes = f.named("writeBLECharacteristicValue");
  assert.deepEqual(writes.map(w => new Uint8Array(w.value)), [bytes.slice(0, 183), bytes.slice(183), bytes.slice(1)]);
  assert.ok(writes.every(w => !Object.hasOwn(w, "writeType")));
});

test("passthrough preserves a caller's slice and empty write, including per-write host policy", async t => {
  const f = fixture();
  const channel = await open(f, { writeWithResponse: false });
  t.after(() => channel.close());
  const slice = Uint8Array.from({ length: 260 }, (_, i) => i).subarray(1, 259);
  for (const [data, writeType] of [[slice, undefined], [new Uint8Array(0), "omit"],
    [Uint8Array.of(42), "write"], [new Uint8Array(0), "writeNoResponse"]]) {
    await channel.write(data, { mode: "passthrough", writeType });
  }
  const writes = f.named("writeBLECharacteristicValue");
  assert.deepEqual(writes.map(w => new Uint8Array(w.value)), [slice, new Uint8Array(0), Uint8Array.of(42), new Uint8Array(0)]);
  assert.deepEqual(writes.map(w => w.writeType), ["writeNoResponse", undefined, "write", "writeNoResponse"]);
  assert.ok(!Object.hasOwn(writes[1], "writeType"));
});

test("watch-only BLE drains past the pull ring and bounds a slow subscriber independently", async t => {
  const f = fixture();
  const ch = await open(f, { ringCapacity: 32 });
  t.after(() => ch.close());
  const fast = ch.watch({ queueCapacity: 2 }).getReader();
  const slow = ch.watch({ queueCapacity: 2 }).getReader();
  for (let frame = 0; frame < 128; frame++) {
    const data = Uint8Array.from({ length: 16 }, (_, i) => (frame + i) & 255);
    f.packet("FF01", data);
    assert.deepEqual((await fast.read()).value, data);
  }
  const tail = Uint8Array.from({ length: 32 }, (_, i) => 126 + (i >= 16 ? 1 : 0) + i % 16);
  assert.deepEqual(await ch.tryRead(256), tail);
  await ch.clearReadBuffer();
  for (let frame = 0; frame < 2; frame++) {
    assert.deepEqual((await slow.read()).value, Uint8Array.from({ length: 16 }, (_, i) => frame + i));
  }
  f.packet("FF01", [255]);
  assert.deepEqual((await slow.read()).value, Uint8Array.of(255));
  await fast.cancel();
  await slow.cancel();
  await ch.close();
  assert.equal(f.listeners.get("BLECharacteristicValueChange").size, 0);
});

test("BLE connection loss and local close retain their first terminal reason", async () => {
  for (const local of [false, true]) {
    const host = fixture();
    const ch = await open(host);
    const states = ch.watchState().getReader();
    assert.equal((await states.read()).value, "connected");
    assert.equal(ch.disconnectReason, undefined);
    if (local) await ch.close();
    host.emit("BLEConnectionStateChange", { deviceId: "printer", connected: false });
    if (local) assert.equal((await states.read()).value, "disconnecting");
    assert.equal((await states.read()).value, "disconnected");
    await ch.close();
    assert.equal(ch.disconnectReason.kind, local ? "localClose" : "bluetoothLinkLost");
    assert.equal((await states.read()).done, true);
  }
});
