import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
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
  const device = Object.assign(new EventTarget(), { id: ad.id, name: ad.displayName,
    async watchAdvertisements(options) { signal = options.signal; } });
  navigatorFor(t, { bluetooth: { getDevices: async () => [device] } });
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
  device.dispatchEvent(Object.assign(new Event("advertisementreceived"), { name: ad.localName, txPower: ad.txPowerDbm,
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
