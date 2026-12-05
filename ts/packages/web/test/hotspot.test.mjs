import assert from "node:assert/strict";
import test from "node:test";
import { UnsupportedError, WifiHotspot } from "../build/esm/index.js";

test("Web reports that it cannot own an ALLBlue hotspot association", async () => {
  await assert.rejects(WifiHotspot.connect({ ssid: "Printer" }), UnsupportedError);
  await assert.rejects(WifiHotspot.currentNetwork(), UnsupportedError);
});
