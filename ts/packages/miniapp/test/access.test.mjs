import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, AccessRequest, createMiniAppALLBlue, PermissionError } from "@allbluex/miniapp";
import { fixture, tick } from "./host.mjs";

const scan = AccessRequest.discover("ble");
const endpoint = { transport: "ble", deviceId: "chosen-printer" };

for (const namespace of ["wx", "uni", "Taro"]) {
  test(namespace + " grant, passive scan and reconnect keep the user's exact device", async t => {
    const f = fixture();
    let grant;
    let prompts = 0;
    f.handlers.getSetting = o => o.success({ authSetting: { "scope.bluetooth": grant } });
    f.api.authorize = o => { assert.equal(o.scope, "scope.bluetooth"); grant = true; prompts++; o.success({}); };
    const sdk = namespace === "wx" ? ALLBlue : createMiniAppALLBlue({ api: f.api });
    if (namespace === "wx") {
      globalThis.wx = f.api;
      t.after(() => { delete globalThis.wx; });
    }
    assert.deepEqual(sdk.supportedTransports(), new Set(["ble"]));
    assert.equal(sdk.supportsTransport("all"), true);
    assert.equal(sdk.supportsTransport("usb"), false);
    assert.equal((await sdk.accessStatus(scan)).status, "permissionNeeded");
    await sdk.devices();
    assert.equal(f.named("openBluetoothAdapter").length, 0);
    await assert.rejects(sdk.open(endpoint, { interactive: false }), PermissionError);
    assert.equal(prompts, 0);
    assert.equal((await sdk.requestAccess(scan)).status, "ready");
    assert.equal((await sdk.accessStatus(scan)).status, "ready");
    const reader = sdk.discover({ transport: "ble", interactive: false }).getReader();
    await tick();
    f.emit("BluetoothDeviceFound", { devices: [{ deviceId: endpoint.deviceId, name: "printer" }] });
    const exact = (await reader.read()).value.toEndpoint();
    await reader.cancel();
    assert.deepEqual(exact, endpoint);
    const access = await sdk.requestAccess(AccessRequest.open(exact));
    assert.deepEqual(access, { status: "ready", endpoint: exact });
    for (let i = 0; i < 2; i++) await (await sdk.open(access.endpoint, { interactive: false })).close();
    assert.equal(prompts, 1);
    assert.deepEqual(f.named("createBLEConnection").map(c => c.deviceId), [endpoint.deviceId, endpoint.deviceId]);
    assert.equal(f.listeners.get("BluetoothDeviceFound").size, 0);
  });
}

test("operation-only host consent occurs inside an interactive operation", async () => {
  const f = fixture();
  delete f.api.getSetting;
  const sdk = createMiniAppALLBlue({ api: f.api });
  assert.equal((await sdk.accessStatus(scan)).status, "unknown");
  assert.equal((await sdk.requestAccess(scan)).status, "requiresOperation");
  await assert.rejects(sdk.discover({ transport: "ble" }).getReader().read(), PermissionError);
  assert.equal(f.named("openBluetoothAdapter").length, 0);
  const channel = await sdk.open(endpoint, { interactive: true });
  assert.equal(f.named("openBluetoothAdapter").length, 1);
  await channel.close();
});

test("observed denial, radio off, unsupported transports and missing host primitives", async () => {
  const f = fixture();
  const sdk = createMiniAppALLBlue({ api: f.api });
  f.api.getSystemSetting = () => ({ bluetoothEnabled: false });
  assert.equal((await sdk.accessStatus(scan)).status, "poweredOff");
  f.api.getAppAuthorizeSetting = () => ({ bluetoothAuthorized: "denied" });
  assert.equal((await sdk.requestAccess(scan)).status, "denied");
  for (const transport of ["usb", "serial", "classic"]) {
    const result = await sdk.accessStatus(AccessRequest.discover(transport));
    assert.equal(result.status, "unsupported");
    assert.match(result.message, /not supported in this MiniApp host/);
  }
  assert.equal((await sdk.requestAccess(AccessRequest.select(endpoint))).status, "unsupported");
  assert.equal((await sdk.requestAccess(AccessRequest.pair({ transport: "classic", deviceId: "scanner" }))).status, "unsupported");
  delete f.api.startBluetoothDevicesDiscovery;
  assert.equal((await sdk.requestAccess(scan)).status, "unsupported");
  assert.equal(f.named("openBluetoothAdapter").length, 0);
});

test("aborting authorization ignores late callbacks and never starts the scan", async () => {
  const f = fixture();
  const sdk = createMiniAppALLBlue({ api: f.api });
  let reply;
  f.handlers.getSetting = o => o.success({ authSetting: {} });
  f.api.authorize = o => { reply = o; };
  const ac = new AbortController();
  const pending = sdk.requestAccess(scan, { signal: ac.signal });
  await tick();
  ac.abort();
  assert.equal((await pending).status, "cancelled");
  reply.success({});
  assert.equal((await sdk.accessStatus(scan)).status, "permissionNeeded");
  const reader = sdk.discover({ transport: "ble", interactive: true }).getReader();
  await tick();
  await reader.cancel();
  reply.success({});
  await tick();
  assert.equal(f.named("openBluetoothAdapter").length, 0);
  assert.equal(f.named("startBluetoothDevicesDiscovery").length, 0);
});

test("equivalent requests share a pending grant, but silent checks never join it", async () => {
  const f = fixture();
  const sdk = createMiniAppALLBlue({ api: f.api });
  let calls = 0;
  let finish;
  f.handlers.getSetting = o => o.success({ authSetting: {} });
  f.api.authorize = o => { calls++; finish = o; };
  const first = sdk.requestAccess(AccessRequest.open(endpoint));
  const second = sdk.requestAccess(AccessRequest.open({ ...endpoint }));
  await tick();
  assert.equal((await sdk.accessStatus(AccessRequest.open(endpoint))).status, "permissionNeeded");
  assert.equal(calls, 1);
  finish.fail({ errMsg: "authorize:fail auth deny" });
  for (const result of await Promise.all([first, second])) assert.equal(result.status, "denied");
});

test("aborted and expired permission queries can be retried", async () => {
  const f = fixture();
  const sdk = createMiniAppALLBlue({ api: f.api });
  f.handlers.getSetting = o => o.fail({ errCode: 10012 });
  assert.equal((await sdk.requestAccess(scan)).status, "timeout");
  delete f.handlers.getSetting;
  assert.equal((await sdk.requestAccess(scan)).status, "ready");
  const ac = new AbortController();
  ac.abort();
  assert.equal((await sdk.accessStatus(scan, { signal: ac.signal })).status, "cancelled");
});


test("MiniApp Local Network Access is unsupported without a host", async () => {
  const request = AccessRequest.localNetwork();
  assert.deepEqual(await ALLBlue.accessStatus(request), { status: "unsupported" });
  assert.deepEqual(await ALLBlue.requestAccess(request), { status: "unsupported" });
  assert.equal((await ALLBlue.requestAccess(request, { signal: AbortSignal.abort() })).status, "cancelled");
});

test("aggregate discovery skips a BLE host that can open devices but cannot scan", async () => {
  const sdk = createMiniAppALLBlue({ api: {
    openBluetoothAdapter() { assert.fail("unexpected Bluetooth activation"); },
    createBLEConnection() { assert.fail("unexpected connection"); },
  } });
  assert.equal(sdk.supportsTransport("ble"), true);
  assert.equal((await sdk.accessStatus(AccessRequest.discover("all"))).status, "ready");
  assert.equal((await sdk.discover().getReader().read()).done, true);
});
