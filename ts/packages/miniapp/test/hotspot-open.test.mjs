import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, BusyError, CancelledError, DisconnectedError, InvalidArgumentError, PermissionError,
  UnsupportedError, createMiniAppALLBlue } from "../build/index.mjs";
import { fixture, tick } from "./net-host.mjs";

const wifi = { ssid: { kind: "exact", value: "Printer" } };
const tcp = { transport: "net", protocol: "tcp", host: "192.168.4.1", port: 9100, wifi };
const udp = { transport: "net", protocol: "udp", remoteHost: tcp.host, remotePort: 9101, wifi };
const printer = { SSID: "Printer", BSSID: "printer-radio" };
function radio() {
  const f = fixture();
  const calls = [];
  let listener;
  const state = { current: undefined };
  Object.assign(f.api, {
    getDeviceInfo: () => ({ platform: "android" }),
    startWifi: async () => { calls.push("start"); return {}; },
    stopWifi: async () => { calls.push("stop"); return {}; },
    getConnectedWifi(o) {
      if (state.current) o.success({ wifi: state.current });
      else o.fail({ errMsg: "not connected" });
    },
    connectWifi: async () => { calls.push("join"); state.current = printer; return {}; },
    onWifiConnected: fn => { listener = fn; },
    offWifiConnected: fn => { if (fn === listener) listener = undefined; },
  });
  const capable = method => {
    const create = f.api[method];
    f.api[method] = () => {
      const s = create();
      let done;
      s.onBindWifi = fn => { done = fn; };
      s.offBindWifi = fn => { if (done === fn) done = undefined; };
      s.bindWifi = ({ BSSID }) => { s.selected = BSSID; queueMicrotask(() => done?.()); };
      return s;
    };
  };
  capable("createTCPSocket");
  return { ...f, calls, state, event: () => listener, udpBinding: () => capable("createUDPSocket"), sdk: createMiniAppALLBlue({ api: f.api }) };
}
for (const namespace of ["wx", "uni", "Taro"]) {
  test(namespace + " open shares one confirmed hotspot across separately routed sockets", async t => {
    const f = radio();
    f.udpBinding();
    globalThis[namespace] = f.api;
    t.after(() => delete globalThis[namespace]);
    const [one, two] = await Promise.all([ALLBlue.open(tcp, { interactive: true }), ALLBlue.open(udp)]);
    t.after(async () => { await one.close(); await two.close(); });
    assert.equal(f.tcp[0].selected, printer.BSSID);
    assert.equal(f.tcp[0].options.bindWifi, true);
    assert.equal(f.udp[0].selected, printer.BSSID);
    assert.deepEqual(f.calls, ["start", "join"]);
    await assert.rejects(ALLBlue.open({ ...tcp, wifi: { ssid: "Another" } }, { interactive: true }), BusyError);
    await one.close();
    await two.write(Uint8Array.of(7));
    assert.deepEqual([...new Uint8Array(f.udp[0].sends[0].message)], [7]);
    assert.deepEqual(f.calls, ["start", "join"]);
    await two.close();
    await two.close();
    assert.deepEqual(f.calls, ["start", "join", "stop"]);
    assert.equal(f.event(), undefined);
  });
}
test("standard UDP bind is unsupported; failed second socket preserves the first", async t => {
  const f = radio();
  await assert.rejects(f.sdk.open({ ...tcp, bind: {} }, { interactive: true }), InvalidArgumentError);
  await assert.rejects(f.sdk.open(udp, { interactive: true }), UnsupportedError);
  assert.deepEqual(f.calls, []);
  f.state.current = printer;
  const first = await f.sdk.open(tcp);
  t.after(() => first.close());
  f.udpBinding();
  const create = f.api.createUDPSocket;
  f.api.createUDPSocket = () => Object.assign(create(), { bind: () => -1 });
  await assert.rejects(f.sdk.open(udp), /UDP bind failed/);
  await first.write(Uint8Array.of(1));
  assert.deepEqual(f.calls, ["start"]);
  await first.close();
  assert.deepEqual(f.calls, ["start", "stop"]);
  assert.deepEqual(f.state.current, printer);
});
test("confirmed network change disconnects both channels; a stale callback cannot close their replacement", async () => {
  const f = radio(); f.udpBinding();
  const first = await f.sdk.open(tcp, { interactive: true });
  const second = await f.sdk.open(udp);
  const old = f.event();
  f.state.current = { ...printer, BSSID: "replacement" };
  old({});
  await tick();
  for (const socket of [first, second]) {
    assert.equal(socket.disconnectReason.kind, "networkLost");
    assert.equal(socket.state, "disconnected");
  }
  const replacement = await f.sdk.open(tcp);
  old({});
  await tick();
  assert.equal(replacement.state, "connected");
  await replacement.close();
});
test("cancelling one pending open preserves the shared join for another", async () => {
  const f = radio();
  let joined;
  f.api.connectWifi = o => { f.calls.push("join"); joined = () => { f.state.current = printer; o.success({}); }; };
  const cancel = new AbortController();
  const first = f.sdk.open(tcp, { interactive: true, signal: cancel.signal });
  const second = f.sdk.open(tcp);
  await tick();
  cancel.abort();
  await assert.rejects(first, CancelledError);
  assert.deepEqual(f.calls, ["start","join"]);
  joined();
  await (await second).close();
  assert.deepEqual(f.calls, ["start","join","stop"]);
});
test("a silent open cannot prompt; denial and wrong identity release the helper", async () => {
  const f = radio();
  await assert.rejects(f.sdk.open(tcp), PermissionError);
  assert.deepEqual(f.calls, ["start","stop"]);
  f.api.connectWifi = o => o.fail({ errCode: 12007 });
  await assert.rejects(f.sdk.open(tcp, { interactive: true }), PermissionError);
  f.api.connectWifi = async () => {
    f.state.current = { ...printer, SSID: "Wrong" };
    return { wifi: printer };
  };
  await assert.rejects(f.sdk.open(tcp, { interactive: true }), DisconnectedError);
  assert.deepEqual(f.calls, ["start","stop","start","stop","start","stop"]);
});
test("iOS requires advertised support for the connect option", async () => {
  const f = radio();
  const sdk = createMiniAppALLBlue({ api: f.api, platform: "ios" });
  await assert.rejects(sdk.open(tcp, { interactive: true }), UnsupportedError);
  assert.deepEqual(f.calls, []);
  f.api.canIUse = path => path === "TCPSocket.connect.object.bindWifi";
  const socket = await sdk.open(tcp, { interactive: true });
  assert.equal(f.tcp.at(-1).options.bindWifi, true);
  await socket.close();
});

test("TCP retry keeps the original join and releases each refused socket", async () => {
  const f = radio();
  const make = f.api.createTCPSocket;
  f.api.createTCPSocket = () => {
    const socket = make();
    if (f.tcp.length === 1) socket.connect = () => queueMicrotask(() => socket.emit("Error", { errno: 111 }));
    return socket;
  };
  const channel = await f.sdk.open(tcp, { interactive: true, retry: { maxAttempts: 2, delayMs: 1, timeoutMs: 1000 } });
  assert.equal(f.tcp.length, 2);
  assert.equal(f.tcp[0].closes, 1);
  assert.deepEqual(f.calls, ["start", "join"]);
  await channel.close();
  assert.deepEqual(f.calls, ["start", "join", "stop"]);
});

test("pre-associated sockets release the host Wi-Fi service on last close", async () => {
  const f = radio();
  f.state.current = printer;
  const first = await f.sdk.open(tcp);
  const second = await f.sdk.open(tcp);
  await first.close();
  assert.deepEqual(f.calls, ["start"]);
  await second.close();
  assert.deepEqual(f.calls, ["start", "stop"]);
  assert.equal(f.event(), undefined);
});
