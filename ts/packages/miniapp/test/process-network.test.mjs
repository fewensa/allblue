import assert from "node:assert/strict";
import test from "node:test";
import { ProcessNetworkBinding, UnsupportedError } from "@allbluex/miniapp";

test("miniapp exposes the unsupported process-binding result independently of per-socket routing", async () => {
  for (const target of [{ binding: { interfaceIndex: 1 } }, { wifi: { ssid: "station" } }]) {
    await assert.rejects(ProcessNetworkBinding.acquire(target), UnsupportedError);
  }
});
