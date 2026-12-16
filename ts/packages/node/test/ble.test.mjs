import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { ALLBlue, BleUuidMatch, CancelledError, isBleChannel, TimeoutError } from "@allbluex/node";

const id = process.env.ALLBLUE_FIXTURE_BLE_ID;
const fixture = { skip: id ? false : "requires ble_sdk_fixture private BlueZ bus", timeout: 8000 };

test("passive adapter and owned BLE advertisement through snapshot and discovery", fixture, async () => {
  assert.equal(await ALLBlue.ble.adapterState(), "on");
  const ac = new AbortController();
  const states = ALLBlue.ble.watchAdapterState({ signal: ac.signal }).getReader();
  assert.equal((await states.read()).value, "on");
  const pending = states.read();
  ac.abort();
  assert.equal((await pending).done, true);

  const snapshot = await ALLBlue.devices({ transport: "ble" });
  const reader = ALLBlue.discover({ transport: "ble" }).getReader();
  const live = (await reader.read()).value;
  await reader.cancel();
  for (const device of [snapshot[0], live]) {
    assert.equal(device.id, id);
    assert.equal(device.name, "Sample device");
    assert.equal(device.detail.address, id);
    assert.equal(device.detail.localName, "Broadcast name");
    assert.equal(device.detail.txPowerDbm, -12);
    assert.deepEqual(device.detail.serviceData["180f"], Uint8Array.of(0, 100));
    assert.deepEqual(device.detail.manufacturerData, [{ companyId: 42, data: Uint8Array.of(1, 2, 3) }]);
  }
});

test("public GATT selection, read, and MTU observation", fixture, async () => {
  await using ch = await ALLBlue.open({ transport: "ble", deviceId: id, preferredMtu: 247,
    profileCandidates: [{ service: BleUuidMatch.prefix("0000ff00"), write: BleUuidMatch.pattern("0000ff02-*") }],
    interChunkDelayMs: 8, overrideChunkSize: 2 });
  assert.equal(isBleChannel(ch), true);
  const info = await ch.profileInfo();
  assert.match(info.writeUuid, /^0000ff02-/);
  assert.equal(info.writeWithResponse, false);
  assert.deepEqual(await ch.readCharacteristic("ff04", { serviceUuid: "ff00", timeoutMs: 1000 }), Uint8Array.of(1, 2, 3));
  assert.equal((await ch.mtu()).effectivePayload, 2);
  const reader = ch.watchMtu().getReader();
  assert.deepEqual((await reader.read()).value, await ch.mtu());
  await reader.cancel();
  await ch.write(Uint8Array.of(5, 6, 7));
});

test("IVT stalls after seven credits and writes only the remaining suffix when enabled", fixture, async () => {
  const packets = async () => (await readFile(process.env.ALLBLUE_FIXTURE_BLE_PACKETS, "utf8")).split("\n").filter(Boolean);
  for (const fallback of [false, true]) {
    await using ch = await ALLBlue.open({ transport: "ble", deviceId: id, profile: "ivt-ff00",
      writeMode: "ivt-ff03", writeStallTimeoutMs: 80, ivtFallbackOnCreditTimeout: fallback, overrideChunkSize: 2 });
    const start = (await packets()).length;
    const write = ch.write(Uint8Array.from({ length: 17 }, (_, i) => i));
    if (fallback) await write;
    else await assert.rejects(write, TimeoutError);
    assert.deepEqual((await packets()).slice(start),
      ["0001","0203","0405","0607","0809","0a0b","0c0d", ...(fallback ? ["0e0f","10"] : [])]);
  }
});

test("targeted BLE reports preserve ACK and cancel before the IVT suffix", fixture, async () => {
  const packets = async () => (await readFile(process.env.ALLBLUE_FIXTURE_BLE_PACKETS, "utf8")).split("\n").filter(Boolean);
  await using ch = await ALLBlue.open({ transport: "ble", deviceId: id, profile: "ivt-ff00", overrideChunkSize: 2 });
  const start = (await packets()).length;
  const value = Uint8Array.from({ length: 17 }, (_, i) => i);
  const writing = ch.writeReport(value, { characteristicUuid: "FF04", withResponse: false, mode: "ivt-ff03" });
  try {
    const deadline = Date.now() + 2000;
    while ((await packets()).length < start + 7 && Date.now() < deadline) await delay(5);
    assert.equal((await packets()).length, start + 7);
  } finally { ch.cancelWrites(); }
  const report = await writing;
  assert.equal(report.outcome, "cancelled");
  assert.equal(report.confirmedBytes, 14);
  assert.equal(report.unsubmittedBytes, 3);
  assert.ok(report.error instanceof CancelledError);

  const observed = [];
  const next = await ch.writeReport(Uint8Array.of(0xaa), {
    characteristicUuid: "FF04", withResponse: true, mode: "single-packet",
    onSubmitted: () => observed.push("submitted"),
  });
  assert.equal(next.outcome, "success");
  assert.equal(next.confirmation, "peerAcknowledged");
  assert.equal(next.confirmedBytes, 1);
  assert.equal(next.observesSubmission, false);
  assert.deepEqual(observed, []);
  const frames = (await packets()).slice(start);
  assert.deepEqual(frames.map(frame => frame.split(" ").at(-1)),
    ["0001", "0203", "0405", "0607", "0809", "0a0b", "0c0d", "aa"]);
});

test("invalid BLE selector and timing fail before connecting", async () => {
  const endpoint = { transport: "ble", deviceId: "unused" };
  await assert.rejects(ALLBlue.open({ ...endpoint, profileCandidates: [{ service: { kind: "all", value: "*" } }] }),
    /selector/);
  await assert.rejects(ALLBlue.open({ ...endpoint, interChunkDelayMs: -1 }), /outside native range/);
  await assert.rejects(ALLBlue.open({ ...endpoint, preferredMtu: 65536 }), /outside native range/);
  await assert.rejects(ALLBlue.open({ ...endpoint, writeStallTimeoutMs: 1.1 }), /outside native range/);
});

test("idle BLE observers leave the worker pool available and cancel pending reads", fixture, async () => {
  const readers = Array.from({ length: 6 }, () => ALLBlue.ble.watchAdapterState().getReader());
  try {
    for (const reader of readers) assert.equal((await reader.read()).value, "on");
    assert.equal(await ALLBlue.ble.adapterState(), "on");
    const pending = readers.map(reader => reader.read());
    await Promise.all(readers.map(reader => reader.cancel()));
    for (const result of await Promise.all(pending)) assert.equal(result.done, true);
  } finally {
    await Promise.all(readers.map(reader => reader.cancel()));
  }
});
