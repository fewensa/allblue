import test from "node:test";
import assert from "node:assert/strict";
import { createMiniAppALLBlue, BusyError, DisconnectedError, InvalidArgumentError, NotFoundError,
  TimeoutError, UnsupportedError } from "@allbluex/miniapp";
import { fixture, full, ivt, tick } from "./host.mjs";

const open = (f, options = {}) => createMiniAppALLBlue({ api: f.api }).open({
  transport: "ble", deviceId: "printer", profile: "ivt-ff00", ...options,
});
const profiles = { FF00: { ...ivt, FF01: { read: true, notify: true } },
  "180f": { "2a19": { read: true } }, "1810": { "2a19": { read: true } } };

test("active read targets a unique address once, copies a long response and preserves notifications", async t => {
  const f = fixture({ profiles });
  const ch = await open(f);
  t.after(() => ch.close());
  await assert.rejects(ch.readCharacteristic("2A19"), InvalidArgumentError);
  await assert.rejects(ch.readCharacteristic("2A19", { serviceUuid: "1100" }), NotFoundError);
  await assert.rejects(ch.readCharacteristic("ff01"), UnsupportedError);
  const bytes = Uint8Array.from({ length: 512 }, (_, i) => i);
  f.handlers.readBLECharacteristicValue = o => {
    f.packet("2a19", [17], "printer", "1810");
    f.packet("2a19", [18], "other", "180f");
    f.packet("ff01", [19]);
    f.emit("BLECharacteristicValueChange", { ...o, value: bytes.buffer });
    bytes.fill(0);
    o.success({});
  };
  const expected = bytes.slice();
  assert.deepEqual(await ch.readCharacteristic(full("2A19"), { serviceUuid: full("180f") }), expected);
  assert.deepEqual(await ch.tryRead(), Uint8Array.of(19));
  assert.equal(f.named("readBLECharacteristicValue").length, 1);
});

test("late replies cannot satisfy a later read, and close ends an outstanding read", async t => {
  const f = fixture({ profiles });
  const ch = await open(f);
  t.after(() => ch.close());
  const read = options => ch.readCharacteristic("2a19", { serviceUuid: "180f", ...options });
  await assert.rejects(read({ timeoutMs: 8 }), TimeoutError);
  await assert.rejects(read(), BusyError);
  f.packet("2a19", [33], "printer", "180f");
  const pending = read();
  await tick();
  const rejected = assert.rejects(pending, DisconnectedError);
  await ch.close();
  await rejected;
});

test("MTU snapshot distinguishes actual Android response, peer limit and effective chunk size", async t => {
  const f = fixture({ platform: "android" });
  f.handlers.setBLEMTU = o => o.success({});
  const ch = await open(f, { preferredMtu: 128 });
  t.after(() => ch.close());
  assert.equal(f.named("setBLEMTU")[0].mtu, 128);
  assert.deepEqual(await ch.mtu(), { effectivePayload: 20 });
  const reader = ch.watchMtu().getReader();
  assert.deepEqual((await reader.read()).value, { effectivePayload: 20 });
  f.emit("BLEMTUChange", { deviceId: "printer", mtu: 67 });
  assert.deepEqual((await reader.read()).value, { attMtu: 67, maxWritePayload: 64, effectivePayload: 64 });
  f.packet("ff03", [2, 8, 0]);
  assert.deepEqual((await reader.read()).value, { attMtu: 67, maxWritePayload: 64, effectivePayload: 8, peerLimit: 8 });
  await reader.cancel();
  const ios = fixture();
  const other = await open(ios);
  t.after(() => other.close());
  assert.throws(() => other.watchMtu(), UnsupportedError);
  assert.equal(await other.mtu().then(value => value.attMtu), undefined);
  assert.equal(ios.named("setBLEMTU").length, 0);
});

for (const fallback of [false, true]) {
  test("IVT zero startup, credit exhaustion, and suffix-only fallback=" + fallback, async t => {
    const f = fixture();
    const ch = await open(f, { writeMode: "ivt-ff03", overrideChunkSize: 2, writeStallTimeoutMs: 12,
      ...(fallback && { ivtFallbackOnCreditTimeout: true }) });
    t.after(() => ch.close());
    const job = ch.write(Uint8Array.of(0, 1, 2, 3, 4));
    const done = fallback ? job : assert.rejects(job, TimeoutError);
    await tick();
    assert.equal(f.named("writeBLECharacteristicValue").length, 0);
    f.packet("ff03", [1, 1]);
    await done;
    assert.deepEqual(f.named("writeBLECharacteristicValue").map(o => [...new Uint8Array(o.value)]),
      fallback ? [[0, 1], [2, 3], [4]] : [[0, 1]]);
  });
}

test("invalid BLE endpoint option values fail before host calls", async () => {
  const f = fixture();
  for (const options of [{ preferredMtu: 22 }, { preferredMtu: 518 }, { writeStallTimeoutMs: -1 }]) {
    await assert.rejects(open(f, options), InvalidArgumentError);
  }
  assert.equal(f.calls.length, 0);
});
