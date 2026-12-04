import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, AccessRequest, createMiniAppALLBlue, UnsupportedError } from "@allbluex/miniapp";

test("MiniApp exposes no Classic chooser, bond or attachment primitive", async () => {
  for (const sdk of [ALLBlue, createMiniAppALLBlue({ api: {} })]) {
    await assert.rejects(sdk.classic.showAccessoryPicker(), UnsupportedError);
    await assert.rejects(sdk.classic.watchAccessories().getReader().read(), UnsupportedError);
    const target = AccessRequest.pair({ transport: "classic", deviceId: "meter" });
    assert.equal((await sdk.accessStatus(target)).status, "unsupported");
    assert.equal((await sdk.requestAccess(target)).status, "unsupported");
  }
});
