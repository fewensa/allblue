import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { AccessRequest } from "@allbluex/core";
import { ALLBlue } from "@allbluex/web";

const ad = JSON.parse(await readFile(new URL("../../../../tests/sdk-contract/fixtures/ble-advertisement.json", import.meta.url)));
function navigatorFor(t, navigator) {
  const original = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { value: navigator, configurable: true });
  t.after(() => original ? Object.defineProperty(globalThis, "navigator", original) : delete globalThis.navigator);
}
test("Web adapter observes permission and never opens a chooser or guesses power", async t => {
  const status = Object.assign(new EventTarget(), { state: "prompt" });
  navigatorFor(t, { bluetooth: { requestDevice: assert.fail, getAvailability: assert.fail },
    permissions: { query: async ({ name }) => { assert.equal(name, "bluetooth"); return status; } } });
  assert.equal(await ALLBlue.ble.adapterState(), "unknown");
  const reader = ALLBlue.ble.watchAdapterState().getReader();
  assert.equal((await reader.read()).value, "unknown");
  status.state = "denied";
  status.dispatchEvent(new Event("change"));
  assert.equal((await reader.read()).value, "unauthorized");
  await reader.cancel();
});
test("Web adapter reports a missing Bluetooth API", async t => {
  navigatorFor(t, {});
  assert.equal(await ALLBlue.ble.adapterState(), "unsupported");
});
test("Web discovery copies available advertising fields and aborts observation", async t => {
  let signal;
  const device = Object.assign(new EventTarget(), { id: ad.id, name: ad.displayName + "\0\0",
    async watchAdvertisements(options) { signal = options.signal; } });
  const invalid = Object.assign(new EventTarget(), { id: "invalid\0id", watchAdvertisements: assert.fail });
  navigatorFor(t, { bluetooth: { getDevices: async () => [invalid, device] } });
  assert.deepEqual((await ALLBlue.devices({ transport: "ble" })).map(d => d.id), [ad.id]);
  const reader = ALLBlue.discover({ transport: "ble" }).getReader();
  const initial = (await reader.read()).value;
  assert.equal(initial.detail.localName, undefined);
  assert.equal(initial.detail.address, undefined);
  assert.equal(initial.toEndpoint().device, device);
  const serviceData = Uint8Array.from(ad.serviceData["180f"]);
  // The Web Bluetooth manufacturer map has a single value per company ID.
  const available = ad.manufacturerData.slice(0, 2);
  const manufacturerData = new Map(available.map(({ companyId, data }) =>
    [companyId, new DataView(Uint8Array.from(data).buffer)]));
  device.dispatchEvent(Object.assign(new Event("advertisementreceived"), { uuids: ["18\0ff"] }));
  device.dispatchEvent(Object.assign(new Event("advertisementreceived"), { name: ad.localName + "\0suffix", txPower: ad.txPowerDbm,
    serviceData: new Map([["180f", new DataView(serviceData.buffer)]]), manufacturerData }));
  const { detail, name } = (await reader.read()).value;
  serviceData.fill(17);
  manufacturerData.values().next().value.setUint8(0, 17);
  assert.equal(name, ad.displayName);
  assert.equal(detail.localName, ad.localName);
  assert.equal(detail.txPowerDbm, ad.txPowerDbm);
  assert.deepEqual([...detail.serviceData["180f"]], ad.serviceData["180f"]);
  assert.deepEqual(detail.manufacturerData.map(({ companyId, data }) => ({ companyId, data: [...data] })), available);
  await reader.cancel();
  assert.equal(signal.aborted, true);
});

test("WebUSB padded descriptors leave distinct device identities", async t => {
  const devices = ["suffix-a", "suffix-b"].map(suffix => ({
    vendorId: 1, productId: 2, serialNumber: "serial\0" + suffix, productName: "Printer\0\0", open() {},
  }));
  let attached = devices;
  navigatorFor(t, { usb: { getDevices: async () => attached } });
  const rows = await ALLBlue.devices({ transport: "usb" });
  assert.deepEqual(rows.map(row => [row.name, row.detail.serialNumber]), [["Printer", "serial"], ["Printer", "serial"]]);
  assert.notEqual(rows[0].id, rows[1].id);
  const endpoint = rows[1].toEndpoint();
  const prepared = await ALLBlue.accessStatus(AccessRequest.open(endpoint));
  assert.equal(prepared.status, "ready");
  assert.equal(prepared.endpoint.device, devices[1]);

  const selectBySerial = serialNumber => ALLBlue.accessStatus(AccessRequest.open({
    transport: "usb", vid: 1, pid: 2, serialNumber,
  }));
  const exact = await selectBySerial(devices[1].serialNumber);
  assert.equal(exact.status, "ready");
  assert.equal(exact.endpoint.device, devices[1]);
  attached = [devices[1]];
  assert.equal((await selectBySerial("serial")).status, "unavailable");
});

test("Web permission listener setup errors end the watch and remove the listener", async t => {
  let listener;
  const status = {
    addEventListener(_, update) { listener = update; throw new Error("setup failed"); },
    removeEventListener(_, update) { assert.equal(listener, update); listener = undefined; },
  };
  navigatorFor(t, { bluetooth: {}, permissions: { query: async () => status } });
  const reader = ALLBlue.ble.watchAdapterState().getReader();
  await assert.rejects(reader.read(), /setup failed/);
  assert.equal(listener, undefined);
});
