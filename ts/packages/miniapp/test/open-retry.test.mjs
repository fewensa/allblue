import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, BusyError, createMiniAppALLBlue, IoError, PermissionError, TimeoutError } from "../build/index.mjs";
import { fixture, tick } from "./host.mjs";
import { fixture as network } from "./net-host.mjs";

const ep = { transport: "ble", deviceId: "printer" };
const retry = { maxAttempts: 2, delayMs: 1, timeoutMs: 1000 };

test("configured global host waits for scan stop, prepares once and closes before retry", async t => {
  const f = fixture();
  globalThis.wx = f.api;
  t.after(() => { delete globalThis.wx; });
  const reader = ALLBlue.discover().getReader();
  await tick();
  let stopped, closed;
  f.handlers.stopBluetoothDevicesDiscovery = opts => { stopped = opts.success; };
  f.handlers.createBLEConnection = opts => { delete f.handlers.createBLEConnection; opts.fail({ errCode: 10003 }); };
  f.handlers.closeBLEConnection = opts => { delete f.handlers.closeBLEConnection; closed = opts.success; };
  const prompts = f.named("getSetting").length;
  const opening = ALLBlue.open(ep, { retry });
  await tick();
  assert.equal(f.named("createBLEConnection").length, 0);
  stopped({});
  await tick();
  assert.equal(f.named("createBLEConnection").length, 1);
  closed({});
  const channel = await opening;
  assert.equal(f.named("getSetting").length, prompts + 1);
  assert.deepEqual(f.named("createBLEConnection").map(c => c.deviceId), ["printer", "printer"]);
  assert.ok(f.named("createBLEConnection").every(c => c.timeout <= retry.timeoutMs));
  assert.equal((await reader.read()).done, true);
  await channel.close();
});

test("cancelled create quarantines the device until the late connection is closed", async () => {
  const f = fixture(), sdk = createMiniAppALLBlue({ api: f.api });
  let late;
  f.handlers.createBLEConnection = opts => { late = opts.success; };
  const abort = new AbortController();
  const opening = sdk.open(ep, { retry, signal: abort.signal });
  await tick();
  abort.abort();
  await assert.rejects(opening, { name: "AbortError" });
  await assert.rejects(sdk.open(ep), BusyError);
  late({});
  await tick();
  assert.equal(f.named("closeBLEConnection").length, 2);
  delete f.handlers.createBLEConnection;
  await (await sdk.open(ep)).close();
});

test("terminal errors and an unacknowledged close never trigger another attempt", async () => {
  for (const [failure, expected] of [[{ errCode: 10001 }, PermissionError], [{ errMsg: "generic failure" }, IoError]]) {
    const f = fixture(), sdk = createMiniAppALLBlue({ api: f.api });
    f.handlers.createBLEConnection = opts => opts.fail(failure);
    await assert.rejects(sdk.open(ep, { retry }), expected);
    assert.equal(f.named("createBLEConnection").length, 1);
  }
  const f = fixture(), sdk = createMiniAppALLBlue({ api: f.api });
  f.handlers.createBLEConnection = opts => opts.fail({ errCode: 10003 });
  f.handlers.closeBLEConnection = () => {};
  await assert.rejects(sdk.open(ep, { retry: { ...retry, timeoutMs: 20 } }), TimeoutError);
  assert.equal(f.named("createBLEConnection").length, 1);
});

test("a host without global performance still times out during scan settlement", async t => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "performance");
  Object.defineProperty(globalThis, "performance", { configurable: true, value: undefined });
  t.after(() => Object.defineProperty(globalThis, "performance", original));
  const f = fixture(), sdk = createMiniAppALLBlue({ api: f.api });
  const reader = sdk.discover().getReader();
  await tick();
  f.handlers.stopBluetoothDevicesDiscovery = () => {};
  await assert.rejects(sdk.open(ep, { retry: { ...retry, timeoutMs: 25 } }), TimeoutError);
  assert.equal(f.named("createBLEConnection").length, 0);
  assert.equal((await reader.read()).done, true);
});

test("TCP retries a refused connect with a fresh socket to the same target", async () => {
  const { api, tcp } = network();
  const make = api.createTCPSocket;
  api.createTCPSocket = () => {
    const s = make();
    if (tcp.length === 1) s.connect = opts => { s.options = opts; queueMicrotask(() => s.emit("Error", { errno: 111 })); };
    return s;
  };
  const sdk = createMiniAppALLBlue({ api });
  const ch = await sdk.open({ transport: "net", protocol: "tcp", host: "127.0.0.1", port: 1299 }, { retry });
  assert.equal(tcp.length, 2);
  assert.deepEqual(tcp[0].options, tcp[1].options);
  assert.equal(tcp[0].closes, 1);
  assert.equal(tcp[0].listeners(), 0);
  await ch.close();
});
