import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";

export async function desktopRadio(api, op, args) {
  if (op === "ASSERT_WIFI_CANCEL") {
    const join = api.connect({ ssid: "Office-0", timeoutMs: 5000 });
    const check = assert.rejects(join, error =>
      error.code === -11 || error.status === -11 || (Number(args[0]) === -5 &&
        (error.name === "AbortError" || error.code === -5 || error.status === -5)));
    const deadline = Date.now() + 3000;
    while (!existsSync(process.env.CONTRACT_WIFI_PENDING)) {
      assert.ok(Date.now() < deadline, "Wi-Fi join never started");
      await delay(5);
    }
    api.cancelConnect();
    await check;
    return;
  }
  const i = op === "ASSERT_WIFI_CURRENT" ? 2 : Number(args[0]);
  const ssid = "Office-" + i;
  const point = op === "ASSERT_WIFI_CURRENT" ? await api.currentNetwork()
    : (await api.scan({ timeoutMs: 3000 })).find(p => p.ssid === ssid);
  assert.equal(point.ssid, ssid);
  assert.equal(point.bssid, "02:00:00:00:00:0" + i);
  assert.equal(point.frequencyMhz, op === "ASSERT_WIFI_CURRENT" ? 5955 : Number(args[1]));
  assert.equal(point.band, ["2.4ghz", "5ghz", "6ghz", "5ghz"][i]);
  assert.equal(point.rssiDbm, i === 3 ? -60 : undefined);
  assert.equal(point.seenTimestampMs, undefined);
  if (op === "ASSERT_WIFI_AP")
    assert.equal(point.security, ["open", "wpa2Personal", "wpa3Personal", "unsupported"][Number(args[2])]);
}

export async function miniAppRadio(Hotspot) {
  const rows = [2412, 5180, 5955].map((frequency, i) => ({
    SSID: "Office-" + i, BSSID: "02:00:00:00:00:0" + i, RSSI: -54 - i,
    frequency, timestamp: 123450 + i, secure: i !== 0,
  }));
  let started;
  const pending = new Promise(resolve => { started = resolve; });
  const api = {
    startWifi: async () => ({}), stopWifi: async () => ({}),
    getWifiList: async () => ({ wifiList: rows }),
    getConnectedWifi: async () => ({ wifi: rows[2] }),
    connectWifi() { started(); return new Promise(() => {}); },
  };
  const helper = new Hotspot({ api, platform: "android" });
  function check(point, i) {
    const r = rows[i];
    assert.deepEqual([point.ssid, point.bssid, point.rssiDbm, point.frequencyMhz, point.seenTimestampMs,
      point.band, point.secure], [r.SSID, r.BSSID, r.RSSI, r.frequency, r.timestamp, ["2.4ghz", "5ghz", "6ghz"][i], r.secure]);
  }
  const points = await helper.scan();
  assert.equal(points.length, rows.length);
  points.forEach(check);
  check(await helper.currentNetwork(), 2);
  await assert.rejects(new Hotspot({ api, platform: "ios" }).scan(), e => e.status === -7);
  const stop = new AbortController();
  const join = helper.connect({ ssid: rows[2].SSID, signal: stop.signal });
  await pending;
  stop.abort();
  await assert.rejects(join, e => e === stop.signal.reason || e.code === -11 || e.status === -11);
}
