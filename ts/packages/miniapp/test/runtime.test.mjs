import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, configureMiniApp, createMiniAppALLBlue, DisconnectedError, NotFoundError,
  IoError, PermissionError, TimeoutError, UnsupportedError } from "../build/index.mjs";
import { fixture, full, ivt, tick } from "./host.mjs";

const endpoint = { transport: "ble", deviceId: "printer" };
const using = f => createMiniAppALLBlue({ api: f.api });

test("wx scan and snapshot share an adapter and preserve host IDs and advertisement bytes", async t => {
  const f = fixture();
  globalThis.wx = f.api;
  globalThis.uni = {};
  t.after(() => { delete globalThis.wx; delete globalThis.uni; });
  f.handlers.openBluetoothAdapter = o => o.fail({ errMsg: "adapter already opened" });
  const raw = { deviceId: "opaque", localName: "Printer", RSSI: -60, advertisServiceUUIDs: ["FF00"],
    advertisData: Uint8Array.of(0x34, 0x12, 1, 2, 3, 10, 11, 12).buffer };
  f.handlers.getBluetoothDevices = o => o.success({ devices: [raw, { deviceId: "ignore" }] });
  f.handlers.getConnectedBluetoothDevices = o => o.success({ devices: [raw] });
  const reader = ALLBlue.discover().getReader();
  await tick();
  const [start] = f.named("startBluetoothDevicesDiscovery");
  assert.deepEqual([start.allowDuplicatesKey, start.interval, start.services], [false, 0, []]);
  f.emit("BluetoothDeviceFound", { devices: [raw, { deviceId: "aabbccddeeff" }] });
  const { value: device } = await reader.read();
  assert.equal(device.name, "Printer");
  assert.equal(device.macAddress, "01:02:03:0A:0B:0C");
  assert.deepEqual(device.toEndpoint(), { transport: "ble", deviceId: "opaque" });
  assert.deepEqual(device.detail.manufacturerData, [{ companyId: 0x1234, data: Uint8Array.of(1, 2, 3, 10, 11, 12) }]);
  assert.deepEqual(device.detail.advertisedServices, ["FF00"]);
  assert.equal((await reader.read()).value.macAddress, "AA:BB:CC:DD:EE:FF");
  const rows = await ALLBlue.devices({ filter: d => d.name === "Printer" });
  assert.equal(rows.length, 1);
  assert.equal(f.named("openBluetoothAdapter").length, 1);
  await reader.cancel();
  assert.equal(f.listeners.get("BluetoothDeviceFound").size, 0);
  assert.equal(f.named("stopBluetoothDevicesDiscovery").length, 1);
});

test("discovery filter, unnamed-device exclusion, and abort", async () => {
  const f = fixture();
  const abort = new AbortController();
  const reader = createMiniAppALLBlue({ api: f.api, allowUnnamedDevices: false })
    .discover({ signal: abort.signal, filter: d => d.id !== "bad" }).getReader();
  await tick();
  f.emit("BluetoothDeviceFound", { devices: [{ deviceId: "empty" }, { deviceId: "bad", name: "Bad" },
    { deviceId: "ok", name: "OK" }] });
  assert.equal((await reader.read()).value.id, "ok");
  abort.abort();
  assert.equal((await reader.read()).done, true);
  await tick();
  assert.equal(f.listeners.get("BluetoothDeviceFound").size, 0);
  assert.equal(f.named("stopBluetoothDevicesDiscovery").length, 1);
});

test("open stops discovery, closes before retry, subscribes flow first and collects immediate credits", async () => {
  const f = fixture();
  const ble = using(f);
  const reader = ble.discover().getReader();
  await tick();
  f.handlers.createBLEConnection = o => {
    delete f.handlers.createBLEConnection;
    o.fail({ errCode: 10003 });
  };
  f.handlers.notifyBLECharacteristicValueChange = o => {
    if (o.characteristicId === "FF03") f.packet("ff03", [1, 1]);
    o.success({});
  };
  const channel = await ble.open({ ...endpoint, writeWithResponse: false }, { retry: { maxAttempts: 2, delayMs: 0, timeoutMs: 3000 } });
  assert.equal((await reader.read()).done, true);
  const sequence = f.calls.map(c => c.name);
  assert.equal(f.named("stopBluetoothDevicesDiscovery").length, 1);
  assert.ok(sequence.indexOf("stopBluetoothDevicesDiscovery") < sequence.indexOf("createBLEConnection"));
  assert.deepEqual(sequence.filter(n => n.endsWith("BLEConnection")),
    ["createBLEConnection", "closeBLEConnection", "createBLEConnection"]);
  assert.deepEqual(f.named("notifyBLECharacteristicValueChange").map(c => c.characteristicId), ["FF03", "FF01"]);
  f.packet(full("FF03"), [2, 3, 0]);
  assert.equal(channel.maxPacketSize, 3);
  const sent = channel.write(Uint8Array.of(255, 1, 2, 3, 4, 255).subarray(1, 5));
  await tick();
  const [first] = f.named("writeBLECharacteristicValue");
  assert.deepEqual([...new Uint8Array(first.value)], [1, 2, 3]);
  assert.equal(first.writeType, "writeNoResponse");
  f.packet("FF03", [1, 1]);
  await sent;
  assert.deepEqual([...new Uint8Array(f.named("writeBLECharacteristicValue")[1].value)], [4]);
  await channel.close();
});

test("uni normalizes UUIDs, clamps Android MTU, tracks events, and falls back without FF03", async t => {
  const f = fixture({ platform: "Android", profiles: { [full("FF00")]: {
    [full("FF02")]: { write: true }, [full("FF01")]: { indicate: true },
  } } });
  globalThis.uni = f.api;
  t.after(() => delete globalThis.uni);
  const channel = await createMiniAppALLBlue({ preferredMtu: 600 }).open({
    ...endpoint, writeType: "write", profile: "ivt-ff00", serviceUuid: "0xFF00", writeMode: "ivt-ff03",
  });
  assert.equal(f.named("setBLEMTU")[0].mtu, 512);
  assert.equal(channel.maxPacketSize, 509);
  f.emit("BLEMTUChange", { deviceId: "printer", mtu: 64 });
  await channel.write(new Uint8Array(64));
  assert.deepEqual(f.named("writeBLECharacteristicValue").map(x => [x.value.byteLength, x.writeType]),
    [[61, "write"], [3, "write"]]);
  await channel.close();
  assert.equal(f.listeners.get("BLEMTUChange").size, 0);
});

test("Taro promises and callbacks settle once, including errMsg failures and configured overrides", async t => {
  const f = fixture({ promise: true });
  globalThis.Taro = f.api;
  t.after(() => { delete globalThis.Taro; configureMiniApp({}); });
  f.handlers.getBluetoothDevices = () => Promise.resolve({ devices: [{ deviceId: "taro" }] });
  assert.equal((await ALLBlue.devices())[0].id, "taro");
  for (const [errCode, type] of [[10000, IoError], [10001, PermissionError], [10003, IoError],
    [10004, NotFoundError], [10005, NotFoundError], [10006, DisconnectedError], [10012, TimeoutError]]) {
    f.handlers.getBluetoothDevices = () => Promise.resolve({ errMsg: "failed", errCode });
    await assert.rejects(ALLBlue.devices(), type);
  }
  configureMiniApp({ api: fixture().api });
  assert.deepEqual(await ALLBlue.devices(), []);
});

test("bounded attempts, stalled connect deadline, abort and unsupported hosts", async () => {
  const f = fixture();
  const ble = using(f);
  f.handlers.createBLEConnection = o => o.fail({ errCode: 10003 });
  await assert.rejects(ble.open(endpoint), IoError);
  assert.equal(f.named("createBLEConnection").length, 1);
  assert.equal(f.named("closeBLEConnection").length, 1);
  f.handlers.createBLEConnection = () => {};
  await assert.rejects(ble.open({ ...endpoint, connectTimeoutMs: 20 }), TimeoutError);
  const abort = new AbortController();
  const pending = ble.open({ ...endpoint, deviceId: "second" }, { signal: abort.signal });
  await tick();
  abort.abort();
  await assert.rejects(pending, { name: "AbortError" });
  await assert.rejects(ble.open({ transport: "usb" }), UnsupportedError);
  await assert.rejects(ALLBlue.devices(), UnsupportedError);
});
