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

test("MiniApp close and abort discard unread state", {timeout: 6000}, async () => {
  for (const action of ["close", "abort"]) {
    const { api, read } = fixture();
    const session = await new MiniAppWifiHotspot({ api }).connect(config);
    try {
      const stop = new AbortController();
      const stream = session.watchState({ signal: stop.signal });
      (await read()).success({ wifi: printer });
      await new Promise(resolve => setImmediate(resolve));
      if (action === "close") await session.close();
      else stop.abort();
      assert.equal((await stream.getReader().read()).done, true);
    } finally { await session.close(); }
  }
});

test("MiniApp transient bridge failures and hidden data stay unknown until explicit loss", {timeout: 6000}, async () => {
  const { api, read } = fixture();
  const session = await new MiniAppWifiHotspot({ api }).connect(config);
  try {
    const watch = session.watchState().getReader();
    (await read()).fail({ errMsg: "getConnectedWifi:fail bridge closed" });
    assert.deepEqual(await watch.read(), result("unknown"));
    api.emit("WifiConnected", {});
    (await read()).success({ wifi: printer });
    assert.deepEqual(await watch.read(), result("connected"));
    api.emit("WifiConnected", {});
    (await read()).success({});
    assert.deepEqual(await watch.read(), result("unknown"));
    api.emit("WifiConnected", {});
    (await read()).success({ connected: false });
    assert.deepEqual(await watch.read(), result("lost"));
    assert.equal((await watch.read()).done, true);
  } finally { await session.close(); }
});

test("MiniApp does not establish a switch from a redacted original SSID", {timeout: 6000}, async () => {
  const { api, read } = fixture();
  api.connectWifi = async () => ({ wifi: { SSID: "<unknown ssid>" } });
  const session = await new MiniAppWifiHotspot({ api }).connect(config);
  try {
    const watch = session.watchState().getReader();
    (await read()).success({ wifi: printer });
    assert.deepEqual(await watch.read(), result("unknown"));
  } finally { await session.close(); }
});

for (const action of ["close", "abort"]) {
  for (const fallback of [false, true]) {
    const runtime = fallback ? "fallback" : "native";
    test("MiniApp " + runtime + " " + action + " discards state after a pending reader releases its lock",
      {timeout: 6000}, async t => {
        if (fallback) {
          const native = globalThis.ReadableStream;
          globalThis.ReadableStream = undefined;
          t.after(() => { globalThis.ReadableStream = native; });
        }
        const { api, read } = fixture();
        const session = await new MiniAppWifiHotspot({ api }).connect(config);
        try {
          const stop = new AbortController();
          const stream = session.watchState({ signal: stop.signal });
          const first = stream.getReader();
          const abandoned = assert.rejects(first.read(), TypeError);
          const finishRead = await read();
          first.releaseLock();
          await abandoned;
          finishRead.success({ wifi: printer });
          await new Promise(resolve => setImmediate(resolve));
          if (action === "close") await session.close();
          else stop.abort();
          assert.equal((await stream.getReader().read()).done, true);
        } finally { await session.close(); }
      });
  }
}
