import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  ALLBlue, configureWasm, FSC_SERVICE_UUID, FSC_WRITE_UUID,
} from "../build/esm/index.js";

const wasm = new URL("../../../../rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm", import.meta.url);
configureWasm(await readFile(wasm));

function navigatorFor(t, navigator) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: navigator });
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, "navigator", previous);
    else delete globalThis.navigator;
  });
}

test("WebUSB uses the granted unit, requested configuration and alternate", async t => {
  const calls = [];
  let deliver;
  const alt = alternateSetting => ({
    alternateSetting, interfaceClass: 7,
    endpoints: [{ type: "bulk", direction: "out", endpointNumber: alternateSetting + 1 },
      { type: "bulk", direction: "in", endpointNumber: 5 }],
  });
  const granted = {
    vendorId: 7, productId: 8, opened: true,
    serialNumber: "granted\0suffix",
    configuration: { configurationValue: 1, interfaces: [] },
    async open() { assert.fail("device already open"); },
    async selectConfiguration(value) {
      calls.push(["configuration", value]);
      this.configuration = { configurationValue: value, interfaces: [
        { interfaceNumber: 3, alternate: alt(1), alternates: [alt(1), alt(0)] },
      ] };
    },
    async claimInterface(n) { calls.push(["claim", n]); },
    async selectAlternateInterface(n, a) { calls.push(["alternate", n, a]); },
    async transferOut(n) { calls.push(["out", n]); return { status: "ok" }; },
    transferIn() { return new Promise(resolve => { deliver = resolve; }); },
    async releaseInterface() {}, async close() {},
  };
  let scans = 0;
  const usb = Object.assign(new EventTarget(), {
    async getDevices() {
      assert.equal(scans++, 0, "opening a discovered handle must bypass enumeration");
      return [{ vendorId: 7, productId: 8 }, granted];
    },
    async requestDevice() { assert.fail("supplied handle must bypass chooser"); },
  });
  navigatorFor(t, { usb });
  const [, selected] = await ALLBlue.devices({ transport: "usb" });
  const endpoint = selected.toEndpoint();
  assert.equal(endpoint.device, granted);
  assert.equal(endpoint.deviceId, selected.id);
  const channel = await ALLBlue.open({ ...endpoint,
    configurationValue: 4, interfaceNumber: 3, alternateSetting: 0, ringCapacity: 32 });
  t.after(() => channel.close());
  await channel.write(Uint8Array.of(42));
  assert.deepEqual(calls, [["configuration", 4], ["claim", 3], ["alternate", 3, 0], ["out", 1]]);
  const watch = channel.watch().getReader();
  const data = Uint8Array.from({ length: 512 }, (_, index) => index % 251);
  deliver({ status: "ok", data: new DataView(data.buffer) });
  assert.deepEqual((await watch.read()).value, data);
  assert.equal((await channel.tryRead()).length, 32);

  granted.transferOut = async () => ({ status: "stall", bytesWritten: 1 });
  const partial = await channel.writeReport(Uint8Array.of(1, 2, 3));
  assert.equal(partial.outcome, "failure");
  assert.equal(partial.confirmation, "osAccepted");
  assert.equal(partial.confirmedBytes, 1);
  assert.equal(partial.unsubmittedBytes, 2);
  assert.equal(partial.submittedUnknownBytes, 0);
  assert.equal(partial.observesSubmission, false);

  const states = channel.watchState().getReader();
  usb.dispatchEvent(Object.assign(new Event("disconnect"), { device: granted }));
  assert.deepEqual(await states.read(), { value: "disconnected", done: false });
  assert.equal(channel.disconnectReason?.kind, "deviceRemoved");
  assert.equal((await states.read()).done, true);
  assert.equal((await watch.read()).done, true);
  await channel.close();
  assert.equal(channel.disconnectReason?.kind, "deviceRemoved");
});

for (const combined of [false, true]) {
  test(combined ? "custom combined characteristic binds once" : "FSC write-only device opens", async t => {
    const lookups = [];
    let starts = 0;
    const sent = [];
    const characteristic = Object.assign(new EventTarget(), {
      uuid: FSC_WRITE_UUID,
      async startNotifications() { starts++; return this; },
      async stopNotifications() { return this; },
      async writeValueWithoutResponse(value) { sent.push(...new Uint8Array(value)); },
    });
    const service = { uuid: FSC_SERVICE_UUID, async getCharacteristic(id) {
      lookups.push(id);
      if (id === FSC_WRITE_UUID) return characteristic;
      throw new DOMException("Missing characteristic", "NotFoundError");
    } };
    const gatt = { async connect() { return this; }, disconnect() {},
      async getPrimaryService() { return service; } };
    const device = Object.assign(new EventTarget(), { id: "chosen", gatt });
    let requests = 0;
    navigatorFor(t, { bluetooth: { async requestDevice(options) {
      requests++;
      if (combined) assert.fail("pre-selected BluetoothDevice must bypass chooser");
      assert.equal(options.acceptAllDevices, true);
      assert.equal("filters" in options, false);
      assert.ok(options.optionalServices.includes(FSC_SERVICE_UUID));
      return device;
    } } });
    const channel = await ALLBlue.open({ transport: "ble", profile: combined ? "custom" : "fsc-uart",
      serviceUuid: FSC_SERVICE_UUID, writeUuid: FSC_WRITE_UUID, acceptAllDevices: true,
      ...(combined ? { device, deviceId: device.id, notifyUuid: FSC_WRITE_UUID } : {}) }, { interactive: !combined });
    assert.equal(requests, combined ? 0 : 1);
    if (combined) {
      const reader = channel.watchPackets().getReader();
      for (const data of [[1, 2], [3, 4, 5]]) {
        characteristic.value = new DataView(Uint8Array.from(data).buffer);
        characteristic.dispatchEvent(new Event("characteristicvaluechanged"));
      }
      for (const data of [[1, 2], [3, 4, 5]]) {
        assert.deepEqual((await reader.read()).value, {
          data: Uint8Array.from(data), serviceUuid: FSC_SERVICE_UUID, characteristicUuid: FSC_WRITE_UUID,
        });
      }
      assert.deepEqual(await channel.tryRead(), Uint8Array.of(1, 2, 3, 4, 5));
      await reader.cancel();
    }
    await channel.write(Uint8Array.of(1, 2));
    await channel.close();
    assert.deepEqual(sent, [1, 2]);
    assert.equal(starts, combined ? 1 : 0);
    assert.equal(lookups.filter(id => id === FSC_WRITE_UUID).length, 1);
  });
}

for (const pullMode of [false, true]) {
  test(`WebUSB ${pullMode ? "pull" : "stream"} reads recover from transfer errors`, async t => {
    const alt = { alternateSetting: 0, interfaceClass: 7, endpoints: [
      { type: "bulk", direction: "out", endpointNumber: 1 },
      { type: "bulk", direction: "in", endpointNumber: 2, packetSize: 64 },
    ] };
    const pending = [];
    const device = {
      vendorId: 7, productId: 8, opened: true,
      configuration: { interfaces: [{ interfaceNumber: 0, alternate: alt, alternates: [alt] }] },
      async open() {}, async claimInterface() {}, async releaseInterface() {}, async close() {},
      transferIn() { return new Promise(resolve => pending.push(resolve)); },
      async transferOut() { return { status: "stall" }; },
    };
    const filters = [{ classCode: 7 }];
    navigatorFor(t, { usb: { async requestDevice(options) {
      assert.deepEqual(options.filters, filters);
      return device;
    } } });
    const channel = await ALLBlue.open({ transport: "usb", pullMode, ...(pullMode ? { device } : { filters }) }, { interactive: !pullMode });
    t.after(() => channel.close());
    assert.equal(pending.length, pullMode ? 0 : 1);
    for (const status of ["stall", "babble"]) {
      const read = channel.read();
      assert.equal(pending.length, 1);
      pending.shift()({ status });
      await assert.rejects(read, error => error.constructor.name === "IoError" && error.message.includes(status));
      assert.equal(channel.state, "connected");
    }
    const bytes = channel.readExact(1);
    pending.shift()({ status: "ok", data: new DataView(Uint8Array.of(42).buffer) });
    assert.deepEqual(await bytes, Uint8Array.of(42));
    assert.equal(pending.length, pullMode ? 0 : 1);
    await assert.rejects(channel.write(Uint8Array.of(1)), /transferOut failed with status stall/);
    assert.equal(channel.state, "connected");
  });
}

function pullUsb(t, transferIn) {
  const alt = { alternateSetting: 0, interfaceClass: 7, endpoints: [
    { type: "bulk", direction: "out", endpointNumber: 1 },
    { type: "bulk", direction: "in", endpointNumber: 2, packetSize: 64 },
  ] };
  const device = {
    opened: true, async open() {}, configuration: { interfaces: [{ interfaceNumber: 0, alternate: alt, alternates: [alt] }] },
    async claimInterface() {}, async releaseInterface() {}, async close() {},
    transferIn,
  };
  navigatorFor(t, { usb: {} });
  return device;
}

test("WebUSB pull mode requests exactly the caller's read length", async t => {
  const transfers = [];
  const device = pullUsb(t, async (ep, length) => {
    transfers.push([ep, length]);
    return { status: "ok", data: new DataView(new ArrayBuffer(length)) };
  });
  const channel = await ALLBlue.open({ transport: "usb", device, pullMode: true });
  t.after(() => channel.close());
  assert.deepEqual(transfers, []);
  for (const length of [7, 3]) assert.equal((await channel.read(length)).length, length);
  assert.deepEqual(transfers, [[2, 7], [2, 3]]);
});

for (const [format, sdk] of [
  ["ESM", await import("@allbluex/web")],
  ["CJS", createRequire(import.meta.url)("@allbluex/web")],
]) {
  sdk.configureWasm(await readFile(wasm));
  test(`WebUSB ${format} pull reads preserve zero-length packets and surface zero-length stalls`, async t => {
    const calls = [];
    const replies = [
      { status: "ok", data: new DataView(new ArrayBuffer(0)) },
      { status: "ok", data: new DataView(Uint8Array.of(42).buffer) },
      { status: "stall" },
      { status: "ok", data: new DataView(new ArrayBuffer(0)) },
    ];
    const device = pullUsb(t, async (ep, length) => {
      calls.push([ep, length]);
      assert.ok(replies.length, "unexpected transferIn");
      return replies.shift();
    });
    const channel = await sdk.ALLBlue.open({ transport: "usb", device, pullMode: true });
    t.after(() => channel.close());
    assert.deepEqual(await channel.read(64), new Uint8Array(0));
    assert.deepEqual(calls, [[2, 64]]);
    assert.deepEqual(await channel.read(8), Uint8Array.of(42));
    await assert.rejects(channel.read(0), error => error instanceof sdk.IoError && /stall/.test(error.message));
    assert.deepEqual(await channel.read(0), new Uint8Array(0));
    assert.deepEqual(calls, [[2, 64], [2, 8], [2, 0], [2, 0]]);
  });
}
