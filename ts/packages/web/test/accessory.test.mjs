import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, AccessRequest, UnsupportedError } from "@allbluex/web";

test("browser Classic selection, events and pairing expose the host limit", async () => {
  await assert.rejects(ALLBlue.classic.showAccessoryPicker(), UnsupportedError);
  await assert.rejects(ALLBlue.classic.watchAccessories().getReader().read(), UnsupportedError);
  const target = AccessRequest.pair({ transport: "classic", deviceId: "meter" });
  assert.equal((await ALLBlue.accessStatus(target)).status, "unsupported");
  assert.equal((await ALLBlue.requestAccess(target)).status, "unsupported");
});
