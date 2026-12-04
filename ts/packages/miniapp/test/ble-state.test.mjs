import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createMiniAppALLBlue } from "../build/index.mjs";
import { fixture, tick } from "./host.mjs";

const vector = JSON.parse(await readFile(new URL("../../../../tests/sdk-contract/fixtures/ble-advertisement.json", import.meta.url)));
test("MiniApp adapter observation is passive, deduplicated and removable", async () => {
  const f = fixture();
  let enabled = false, auth = "authorized";
  f.api.getSystemSetting = () => ({ bluetoothEnabled: enabled });
  f.api.getAppAuthorizeSetting = () => ({ bluetoothAuthorized: auth });
  const ble = createMiniAppALLBlue({ api: f.api }).ble;
  assert.equal(await ble.adapterState(), "off");
  const abort = new AbortController();
  const reader = ble.watchAdapterState({ signal: abort.signal }).getReader();
  assert.equal((await reader.read()).value, "off");
  enabled = true;
  f.emit("BluetoothAdapterStateChange", { available: true });
  f.emit("BluetoothAdapterStateChange", { available: true });
  auth = "denied";
  f.emit("BluetoothAdapterStateChange", { available: false });
  assert.equal((await reader.read()).value, "on");
  assert.equal((await reader.read()).value, "unauthorized");
  abort.abort();
  assert.equal((await reader.read()).done, true);
  assert.equal(f.listeners.get("BluetoothAdapterStateChange").size, 0);
  assert.equal(f.named("openBluetoothAdapter").length, 0);
});

test("MiniApp distinguishes unknown readiness, unsupported hosts and late snapshots", async () => {
  const f = fixture();
  const ble = createMiniAppALLBlue({ api: f.api }).ble;
  f.api.getBluetoothAdapterState = o => o.fail({ errCode: 10001 });
  assert.equal(await ble.adapterState(), "unknown");
  let reply;
  f.api.getBluetoothAdapterState = o => { reply = o.success; };
  const reader = ble.watchAdapterState().getReader();
  f.emit("BluetoothAdapterStateChange", { available: true });
  assert.equal((await reader.read()).value, "on");
  await reader.cancel();
  reply({ available: false });
  await tick();
  assert.equal(f.listeners.get("BluetoothAdapterStateChange").size, 0);
  const unsupported = createMiniAppALLBlue({ api: {} }).ble;
  assert.equal(await unsupported.adapterState(), "unsupported");
  const once = unsupported.watchAdapterState().getReader();
  assert.equal((await once.read()).value, "unsupported");
  assert.equal((await once.read()).done, true);
});

test("MiniApp copies all advertised records and keeps opaque IDs separate from addresses", async () => {
  const f = fixture();
  const manufacturerData = vector.manufacturerData.map(({ companyId, data }) =>
    ({ companyId, data: Uint8Array.from(data).buffer }));
  const payload = Uint8Array.from(vector.serviceData["180f"]);
  f.handlers.getBluetoothDevices = o => o.success({ devices: [
    { deviceId: vector.id, name: vector.displayName, localName: vector.localName, manufacturerData,
      txPowerLevel: vector.txPowerDbm, serviceData: { "180f": payload.buffer } },
    { deviceId: "empty" },
  ] });
  const [device, empty] = await createMiniAppALLBlue({ api: f.api }).devices();
  payload.fill(17);
  new Uint8Array(manufacturerData[0].data).fill(17);
  assert.equal(device.name, vector.displayName);
  assert.equal(device.detail.localName, vector.localName);
  assert.equal(device.detail.txPowerDbm, vector.txPowerDbm);
  assert.equal(device.detail.address, undefined);
  assert.equal(device.toEndpoint().deviceId, vector.id);
  assert.deepEqual(device.detail.manufacturerData.map(({ companyId, data }) => ({ companyId, data: [...data] })), vector.manufacturerData);
  assert.deepEqual([...device.detail.serviceData["180f"]], vector.serviceData["180f"]);
  for (const key of ["localName", "address", "txPowerDbm", "serviceData"]) assert.equal(empty.detail[key], undefined);
});
