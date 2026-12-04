import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, createMiniAppALLBlue, UnsupportedError } from "../build/index.mjs";
import { fixture, tick } from "./host.mjs";
import { fixture as sockets } from "./net-host.mjs";

test("two namespaces share a BLE scan and its current state through the last stop acknowledgement", async t => {
  const f = fixture();
  globalThis.wx = f.api;
  t.after(() => delete globalThis.wx);
  const sdk = createMiniAppALLBlue({ api: f.api });
  const state = ALLBlue.watchDiscoveryState("all").getReader();
  assert.equal((await state.read()).value, false);
  await sdk.devices();
  assert.equal(sdk.isDiscovering("all"), false);
  let acknowledge;
  f.handlers.startBluetoothDevicesDiscovery = op => { acknowledge = op.success; };
  const a = sdk.discover().getReader();
  const b = ALLBlue.discover().getReader();
  await tick();
  assert.equal(sdk.isDiscovering("ble"), false);
  acknowledge({});
  assert.equal((await state.read()).value, true);
  assert.equal(f.named("startBluetoothDevicesDiscovery").length, 1);
  const late = sdk.watchDiscoveryState("ble").getReader();
  assert.equal((await late.read()).value, true);
  await a.cancel();
  assert.equal(sdk.isDiscovering("ble"), true);
  assert.equal(f.named("stopBluetoothDevicesDiscovery").length, 0);
  f.handlers.stopBluetoothDevicesDiscovery = op => { acknowledge = op.success; };
  const stop = b.cancel();
  await tick();
  assert.equal(ALLBlue.isDiscovering("all"), true);
  acknowledge({});
  await stop;
  assert.equal((await state.read()).value, false);
  assert.equal((await late.read()).value, false);
  await state.cancel();
  await late.cancel();
});

test("cancel before start, startup failure, and old host events leave subsequent scans isolated", async () => {
  const f = fixture();
  const sdk = createMiniAppALLBlue({ api: f.api });
  await sdk.discover().cancel();
  assert.equal(f.named("startBluetoothDevicesDiscovery").length, 0);
  f.handlers.startBluetoothDevicesDiscovery = op => op.fail({ errCode: 10001 });
  await assert.rejects(sdk.discover().getReader().read(), { status: -3 });
  assert.equal(sdk.isDiscovering("ble"), false);
  delete f.handlers.startBluetoothDevicesDiscovery;
  const first = sdk.discover().getReader();
  await tick();
  const [old] = f.listeners.get("BluetoothDeviceFound");
  f.emit("BluetoothAdapterStateChange", { discovering: false });
  assert.equal((await first.read()).done, true);
  assert.equal(sdk.isDiscovering("ble"), false);
  const second = sdk.discover().getReader();
  await tick();
  old({ devices: [{ deviceId: "stale" }] });
  f.emit("BluetoothDeviceFound", { devices: [{ deviceId: "fresh" }] });
  assert.equal((await second.read()).value.deviceId, "fresh");
  await second.cancel();
});

test("TCP natural completion and UDP errors update aggregate state across overlapping probes", async () => {
  const { api, udp } = sockets();
  const sdk = createMiniAppALLBlue({ api });
  const watcher = sdk.watchDiscoveryState("net").getReader();
  const probe = sdk.discover({ transport: "net", net: { udpProbes: [
    { target: "127.0.0.1", port: 4321, payload: new Uint8Array(1) },
  ] } }).getReader();
  const candidates = sdk.discover({ transport: "net", net: { tcpCandidates: [{ host: "127.0.0.1", port: 4321 }] } });
  for await (const found of candidates) assert.equal(found.detail.protocol, "tcp");
  assert.equal(sdk.isDiscovering("all"), true);
  udp[0].emit("Error", { errMsg: "permission denied" });
  await assert.rejects(probe.read(), { status: -3 });
  assert.equal(sdk.isDiscovering("all"), false);
  for (const expected of [false, true, false]) assert.equal((await watcher.read()).value, expected);
  await watcher.cancel();
  for (const transport of ["usb", "serial", "classic", "ble"]) {
    assert.throws(() => sdk.isDiscovering(transport), UnsupportedError);
    await assert.rejects(sdk.discover({ transport }).getReader().read(), UnsupportedError);
  }
});
