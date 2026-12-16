import assert from "node:assert/strict";
import test from "node:test";
import { CancelledError, createMiniAppALLBlue, DeviceUnavailableError, DisconnectedError, IoError, MiniAppWifiHotspot,
  PermissionDeniedError, PermissionError, TimeoutError, UnsupportedError, wifiBandFromFrequencyMhz } from "../build/index.mjs";
import { events, fixture, tick } from "./net-host.mjs";

const accessPoint = { SSID: "test network", BSSID: "test-bssid", secure: true, signalStrength: 64 };
function radio(platform = "android") {
  const calls = [];
  const api = events({
    getDeviceInfo: () => ({ platform }),
    startWifi(o) { calls.push("start"); o.success({}); },
    stopWifi(o) { calls.push("stop"); o.success({}); },
    getWifiList(o) {
      this.emit("GetWifiList", { wifiList: [accessPoint] });
      o.success({ errMsg: "getWifiList:ok" });
    },
    getConnectedWifi: async () => ({ wifi: accessPoint }),
    connectWifi(o) { calls.push([o.SSID, o.password, o.partialInfo]); o.success({}); },
  }, ["GetWifiList"]);
  return { api, calls };
}
test("wx Android scan listens before requesting, returns access points and releases the radio", async t => {
  const { api, calls } = radio();
  globalThis.wx = api;
  t.after(() => delete globalThis.wx);
  const points = await new MiniAppWifiHotspot().scan();
  assert.deepEqual(points, [{ ssid: accessPoint.SSID, bssid: accessPoint.BSSID, secure: true, signalStrength: 64, rssiDbm: -68, band: "unknown" }]);
  await assert.rejects(new MiniAppWifiHotspot({ api }).connect({ ssid: "test", security: "unsupported" }), UnsupportedError);
  assert.equal(api.listeners(), 0);
  assert.deepEqual(calls, ["start", "stop"]);
});
test("uni iOS scan is unsupported before starting Wi-Fi; currentNetwork reports only host values", async t => {
  const { api, calls } = radio("iOS");
  globalThis.uni = api;
  t.after(() => delete globalThis.uni);
  const helper = new MiniAppWifiHotspot();
  await assert.rejects(helper.scan(), UnsupportedError);
  assert.deepEqual(calls, []);
  const network = await helper.currentNetwork();
  assert.equal(network.ssid, accessPoint.SSID);
  assert.deepEqual(network.binding, { bindWifi: true, bssid: accessPoint.BSSID });
  assert.equal(network.gatewayIp, undefined);
  api.getConnectedWifi = async () => ({ wifi: { ...accessPoint, gatewayIp: "reported-gateway" } });
  assert.equal((await helper.currentNetwork()).gatewayIp, "reported-gateway");
  api.getConnectedWifi = o => o.fail({ errMsg: "not connected" });
  assert.equal(await helper.currentNetwork(), null);
});
test("Taro connect settles once across callbacks and promises, sharing Wi-Fi until both sessions close", async t => {
  const { api, calls } = radio();
  globalThis.Taro = api;
  t.after(() => delete globalThis.Taro);
  const helper = new MiniAppWifiHotspot();
  api.startWifi = o => { calls.push("start"); o.success({}); return Promise.reject({ errCode: 12005 }); };
  const config = { ssid: accessPoint.SSID, passphrase: "test-passphrase", partialInfo: true };
  const [one, two] = await Promise.all([helper.connect(config), helper.connect(config)]);
  assert.equal(one.info.ssid, accessPoint.SSID);
  assert.deepEqual(calls, ["start", [config.ssid, config.passphrase, true], [config.ssid, config.passphrase, true]]);
  await helper.currentNetwork();
  await Promise.all([one.close(), one.close()]);
  assert.equal(calls.includes("stop"), false);
  await two.close();
  assert.equal(calls.filter(call => call === "stop").length, 1);
});
test("Wi-Fi failure codes, deadlines, and abort release the scan listener and session", async () => {
  const { api, calls } = radio();
  const helper = new MiniAppWifiHotspot({ api });
  for (const [errCode, type] of [[12005, DeviceUnavailableError], [12007, PermissionDeniedError],
    [12003, TimeoutError], [12001, UnsupportedError], [12010, IoError]]) {
    api.connectWifi = async () => ({ errCode, errMsg: "connectWifi:fail" });
    await assert.rejects(helper.connect({ ssid: accessPoint.SSID }), type);
  }
  api.startWifi = o => o.fail({ errCode: 12007 });
  await assert.rejects(helper.currentNetwork(), PermissionError);
  api.startWifi = o => { calls.push("start"); o.success({}); };
  api.getWifiList = async () => ({ errMsg: "getWifiList:ok" });
  await assert.rejects(helper.scan({ timeoutMs: 8 }), TimeoutError);
  assert.equal(api.listeners(), 0);
  const stop = new AbortController();
  const pending = helper.scan({ signal: stop.signal });
  await tick();
  stop.abort();
  await assert.rejects(pending, error => error instanceof CancelledError && error.cause === stop.signal.reason);
  assert.equal(api.listeners(), 0);
  await tick();
  assert.equal(calls.filter(call => call === "start").length, calls.filter(call => call === "stop").length);
});
test("Android TCP waits for native BSSID binding and cleans up a socket lost during binding", async () => {
  const { api, tcp } = fixture();
  Object.assign(api, radio().api);
  const create = api.createTCPSocket;
  api.createTCPSocket = () => {
    const socket = create();
    const binding = events({}, ["BindWifi"]);
    socket.onBindWifi = binding.onBindWifi;
    socket.offBindWifi = binding.offBindWifi;
    socket.boundEvent = () => binding.emit("BindWifi");
    socket.bindingListeners = binding.listeners;
    socket.bindWifi = options => { socket.bound = options; };
    return socket;
  };
  const allblue = createMiniAppALLBlue({ api });
  const endpoint = { transport: "net", protocol: "tcp", host: "peer.test", port: 4731, bindWifi: true };
  const opening = allblue.open(endpoint);
  await tick();
  assert.deepEqual(tcp[0].bound, { BSSID: accessPoint.BSSID });
  assert.equal(tcp[0].options, undefined);
  tcp[0].boundEvent();
  await (await opening).close();
  const failed = allblue.open({ ...endpoint, bind: { bssid: accessPoint.BSSID } });
  tcp[1].emit("Close");
  await assert.rejects(failed, DisconnectedError);
  assert.ok(tcp.every(socket => !socket.listeners() && !socket.bindingListeners()));
});

test("scan, current network, and session info share normalized radio measurements", async t => {
  const { api } = radio();
  const raw = { ...accessPoint, RSSI: -47, frequency: 5180, timestamp: 12345 };
  const expected = { ssid: raw.SSID, bssid: raw.BSSID, secure: true, signalStrength: 64,
    rssiDbm: -47, frequency: 5180, frequencyMhz: 5180, seenTimestampMs: 12345, band: "5ghz" };
  api.getWifiList = async () => ({ wifiList: [raw, { SSID: "weak", signalStrength: -80, frequency: 2412 }] });
  api.getConnectedWifi = async () => ({ wifi: raw });
  api.connectWifi = async () => ({ wifi: { ...raw, frequency: 5955 } });
  const helper = new MiniAppWifiHotspot({ api });
  const [first, second] = await helper.scan();
  assert.deepEqual(first, expected);
  assert.deepEqual(second, { ssid: "weak", signalStrength: -80, rssiDbm: -80, frequency: 2412,
    frequencyMhz: 2412, band: "2.4ghz" });
  const binding = { bindWifi: true, bssid: raw.BSSID };
  assert.deepEqual(await helper.currentNetwork(), { ...expected, binding });
  const session = await helper.connect({ ssid: raw.SSID });
  t.after(() => session.close());
  assert.deepEqual(session.info, { ...expected, binding, frequency: 5955, frequencyMhz: 5955, band: "6ghz" });
});

test("Wi-Fi bands include their boundary frequencies and report unknown across gaps", () => {
  for (const [band, frequencies] of [
    ["2.4ghz", [2400, 2500]], ["5ghz", [4900, 5900]], ["6ghz", [5925, 7125]],
    ["unknown", [undefined, 2399, 2501, 4899, 5901, 5924, 7126]],
  ]) {
    for (const frequency of frequencies) assert.equal(wifiBandFromFrequencyMhz(frequency), band);
  }
});

test("direct joins reject unsupported ownership and release a mismatched association", async () => {
  const { api, calls } = radio();
  const helper = new MiniAppWifiHotspot({ api });
  await assert.rejects(helper.connect({ ssid: "Printer", joinOnce: false }), UnsupportedError);
  await assert.rejects(helper.connect({ ssid: { kind: "prefix", value: "Print" } }), UnsupportedError);
  assert.deepEqual(calls, []);
  await assert.rejects(helper.connect({ ssid: "Printer", joinOnce: true }), DisconnectedError);
  assert.deepEqual(calls, ["start", ["Printer", "", undefined], "stop"]);
  delete api.stopWifi;
  await assert.rejects(helper.connect({ ssid: "Printer" }), UnsupportedError);
  assert.equal(calls.length, 3);
});
