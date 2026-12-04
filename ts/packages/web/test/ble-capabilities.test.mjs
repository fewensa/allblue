import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { ALLBlue, configureWasm, canonicalBleUuid, DisconnectedError, InvalidArgumentError, isBleChannel,
  NotFoundError, TimeoutError, UnsupportedError } from "@allbluex/web";

const root = new URL("../../../../", import.meta.url);
configureWasm(await readFile(new URL("rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm", root)));
const vector = JSON.parse(await readFile(new URL("tests/sdk-contract/fixtures/ble-profile-candidates.json", root)));

function host(t, table) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { bluetooth: {} } });
  t.after(() => previous ? Object.defineProperty(globalThis, "navigator", previous) : delete globalThis.navigator);
  const writes = [], starts = [], times = [];
  const services = Object.entries(table).map(([id, fields]) => {
    const chars = Object.entries(fields).map(([id, properties]) => Object.assign(new EventTarget(), {
      uuid: canonicalBleUuid(id), properties,
      async startNotifications() { starts.push(id); return this; },
      async stopNotifications() { return this; },
      async writeValueWithoutResponse(value) { times.push(Date.now()); writes.push([...new Uint8Array(value)]); },
    }));
    return { uuid: canonicalBleUuid(id), async getCharacteristics() { return chars; }, async getCharacteristic(id) {
      const match = chars.find(c => c.uuid === id);
      if (!match) throw new DOMException("missing", "NotFoundError");
      return match;
    } };
  });
  const gatt = { connected: false, async connect() { this.connected = true; return this; },
    disconnect() { this.connected = false; }, async getPrimaryServices() { return services; }, async getPrimaryService(id) {
      const service = services.find(s => s.uuid === id);
      if (!service) throw new DOMException("missing", "NotFoundError");
      return service;
    } };
  const device = Object.assign(new EventTarget(), { id: "printer", gatt });
  return { device, writes, times, starts, async char(service, id) {
    return (await gatt.getPrimaryService(canonicalBleUuid(service))).getCharacteristic(canonicalBleUuid(id));
  }, open: options => ALLBlue.open({ transport: "ble", device, ...options }) };
}

test("targeted acknowledged Web Bluetooth write retains progress through a cutoff", { timeout: 5000 }, async t => {
  const f = host(t, { FF00: {
    FF02: { writeWithoutResponse: true }, FF01: { notify: true }, FF03: { indicate: true }, FF04: { write: true },
  } });
  const ch = await f.open({ profile: "ivt-ff00", overrideChunkSize: 2 });
  t.after(() => ch.close());
  const target = await f.char("ff00", "ff04");
  const started = Promise.withResolvers();
  const release = Promise.withResolvers();
  const packets = [];
  target.writeValueWithResponse = async data => {
    packets.push([...new Uint8Array(data)]);
    if (packets.length === 1) { started.resolve(); await release.promise; }
  };
  const options = { characteristicUuid: "FF04", withResponse: true, mode: "chunked",
    onSubmitted: () => assert.fail("Web Bluetooth does not supply a separate submission event") };
  const writing = ch.writeReport(Uint8Array.of(1, 2, 3, 4, 5), options);
  await started.promise;
  const queued = ch.writeReport(Uint8Array.of(0xff), options);
  ch.cancelWrites();
  assert.equal((await queued).unsubmittedBytes, 1);
  release.resolve();
  const report = await writing;
  assert.equal(report.outcome, "cancelled");
  assert.equal(report.confirmation, "peerAcknowledged");
  assert.equal(report.confirmedBytes, 2);
  assert.equal(report.unsubmittedBytes, 3);
  assert.deepEqual(packets, [[1, 2]]);
  const next = await ch.writeReport(Uint8Array.of(6), options);
  assert.equal(next.outcome, "success");
  assert.deepEqual(packets, [[1, 2], [6]]);
  f.device.dispatchEvent(new Event("gattserverdisconnected"));
  assert.equal(ch.disconnectReason?.kind, "bluetoothLinkLost");
});

test("granted services support profile diagnostics, paced writes and a single targeted status read", async t => {
  const f = host(t, vector.services);
  await assert.rejects(f.open({ profileCandidates: [vector.ambiguous] }), InvalidArgumentError);
  const ch = await f.open({ profileCandidates: vector.candidates, interChunkDelayMs: 8, overrideChunkSize: 2 });
  t.after(() => ch.close());
  assert.equal(isBleChannel(ch), true);
  assert.deepEqual(await ch.profileInfo(), { serviceUuid: canonicalBleUuid("fff0"), writeUuid: canonicalBleUuid("fff1"),
    notifyUuid: canonicalBleUuid("fff2"), writeWithResponse: false, writeMode: "chunked" });
  assert.deepEqual(await ch.mtu(), { effectivePayload: 2 });
  assert.throws(() => ch.watchMtu(), UnsupportedError);
  await ch.write(Uint8Array.of(1, 2, 3, 4, 5));
  assert.deepEqual(f.writes, [[1, 2], [3, 4], [5]]);
  assert.ok(f.times[1] >= f.times[0] + 8 && f.times[2] >= f.times[1] + 8);
  await assert.rejects(ch.readCharacteristic("2A19"), InvalidArgumentError);
  await assert.rejects(ch.readCharacteristic("abcd"), NotFoundError);
  await assert.rejects(ch.readCharacteristic("fff1"), UnsupportedError);
  const status = await f.char("180f", "2a19");
  const buffer = Uint8Array.from({ length: 512 }, (_, i) => i);
  let reads = 0;
  status.readValue = async () => { reads++; return new DataView(buffer.buffer); };
  const bytes = await ch.readCharacteristic("2a19", { serviceUuid: "180f" });
  assert.equal(reads, 1);
  assert.deepEqual(bytes, buffer);
  buffer.fill(0);
  assert.equal(bytes[511], 255);
  status.readValue = () => new Promise(() => {});
  await assert.rejects(ch.readCharacteristic("2a19", { serviceUuid: "180f", timeoutMs: 5 }), TimeoutError);
  const pending = assert.rejects(ch.readCharacteristic("2a19", { serviceUuid: "180f" }), DisconnectedError);
  await ch.close();
  await pending;
});

for (const fallback of [false, true]) {
  test("IVT credits gate the first packet and fallback only sends the suffix: " + fallback, async t => {
    const f = host(t, { FF00: { FF02: { writeWithoutResponse: true }, FF01: { notify: true }, FF03: { indicate: true } } });
    const ch = await f.open({ profile: "ivt-ff00", overrideChunkSize: 2, writeStallTimeoutMs: 25, ivtFallbackOnCreditTimeout: fallback });
    t.after(() => ch.close());
    assert.deepEqual(f.starts, ["FF03", "FF01"]);
    const op = ch.write(Uint8Array.of(0, 1, 2, 3, 4));
    const done = fallback ? op : assert.rejects(op, TimeoutError);
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(f.writes, []);
    const flow = await f.char("ff00", "ff03");
    flow.value = new DataView(Uint8Array.of(1, 1).buffer);
    flow.dispatchEvent(new Event("characteristicvaluechanged"));
    await done;
    assert.deepEqual(f.writes, fallback ? [[0, 1], [2, 3], [4]] : [[0, 1]]);
  });
}
