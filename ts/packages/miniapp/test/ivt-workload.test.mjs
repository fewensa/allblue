import assert from "node:assert/strict";
import test from "node:test";
import { runMiniAppIvt } from "../example/ivt-workload.mjs";
import { fixture } from "./host.mjs";

for (const fallback of [false, true]) {
  test("IVT bench records startup, actual host writes and settlement, fallback=" + fallback, async () => {
    const f = fixture();
    f.handlers.notifyBLECharacteristicValueChange = o => {
      if (o.characteristicId.toLowerCase() === "ff01" && o.state) {
        f.packet("ff03", [2, 2, 0]);
        f.packet("ff03", [1, 1]);
      }
      o.success({});
    };
    const events = [];
    const run = runMiniAppIvt({ api: f.api, platform: "ios", deviceId: "printer", payload: Uint8Array.of(0, 1, 2),
      record: e => events.push(e), writeStallTimeoutMs: 20, ivtFallbackOnCreditTimeout: fallback });
    if (fallback) await run; else await assert.rejects(run, /credit|timeout/i);
    assert.deepEqual(events.filter(e => e.event === "ff03").map(e => e.hex), ["020200","0101"]);
    assert.deepEqual(events.filter(e => e.event === "hostWriteSubmitted").map(e => e.hex), fallback ? ["0001","02"] : ["0001"]);
    assert.deepEqual(events.filter(e => e.event === "hostWriteSettled").map(e => [e.seq, e.ok]),
      fallback ? [[1,true],[2,true]] : [[1,true]]);
    assert.equal(events.at(-1).event, fallback ? "writeReturned" : "error");
    assert.equal(f.listeners.get("BLECharacteristicValueChange").size, 0);
  });
}
