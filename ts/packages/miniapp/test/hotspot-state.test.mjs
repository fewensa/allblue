import assert from "node:assert/strict";
import test from "node:test";
import { MiniAppWifiHotspot, UnsupportedError } from "../build/index.mjs";
import { events } from "./net-host.mjs";

const printer = { SSID: "Printer", BSSID: "printer-radio" };
const config = { ssid: printer.SSID };

function fixture() {
  const pending = [];
  const api = events({
    startWifi: async () => ({}),
    stopWifi: async () => ({}),
    connectWifi: async () => ({ wifi: printer }),
    getConnectedWifi(options) { pending.push(options); },
  }, ["WifiConnected"]);
  return {
    api,
    async read() {
      while (!pending.length) await new Promise(resolve => setTimeout(resolve, 5));
      return pending.shift();
    },
  };
}

const result = value => ({ value, done: false });

test("explicit session observes fresh state, recovers from redaction, and ends on replacement", {timeout: 6000}, async () => {
  const { api, read } = fixture();
  const session = await new MiniAppWifiHotspot({ api }).connect(config);
  try {
    const first = session.watchState().getReader();
    (await read()).success({ wifi: printer });
    assert.deepEqual(await first.read(), result("connected"));
    const second = session.watchState().getReader();
    (await read()).success({ wifi: printer });
    assert.deepEqual(await second.read(), result("connected"));
    api.emit("WifiConnected", {});
    (await read()).success({ wifi: { SSID: "" } });
    assert.deepEqual(await first.read(), result("unknown"));
    assert.deepEqual(await second.read(), result("unknown"));
    await second.cancel();
    api.emit("WifiConnected", {});
    (await read()).success({ wifi: printer });
    assert.deepEqual(await first.read(), result("connected"));
    api.emit("WifiConnected", {});
    (await read()).success({ wifi: { SSID: "Office" } });
    assert.deepEqual(await first.read(), result("lost"));
    assert.equal((await first.read()).done, true);
    assert.equal(api.listeners(), 0);
  } finally { await session.close(); }
});

test("last cancellation restarts observation, and close discards an in-flight reply", {timeout: 6000}, async () => {
  const { api, read } = fixture();
  const session = await new MiniAppWifiHotspot({ api }).connect(config);
  try {
    const first = session.watchState().getReader();
    const stale = await read();
    await first.cancel();
    assert.equal(api.listeners(), 0);
    stale.success({ wifi: { SSID: "Office" } });
    const second = session.watchState().getReader();
    (await read()).success({ wifi: printer });
    assert.deepEqual(await second.read(), result("connected"));
    api.emit("WifiConnected", {});
    const pending = await read();
    await session.close();
    pending.fail({ errMsg: "Wi-Fi not connected" });
    assert.equal((await second.read()).done, true);
    assert.equal(api.listeners(), 0);
  } finally { await session.close(); }
});

test("a MiniApp that can join but cannot read connected Wi-Fi reports unsupported", async () => {
  const { api } = fixture();
  delete api.getConnectedWifi;
  const session = await new MiniAppWifiHotspot({ api }).connect(config);
  try {
    await assert.rejects(session.watchState().getReader().read(), UnsupportedError);
  } finally { await session.close(); }
});
