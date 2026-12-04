import assert from "node:assert/strict";
import test from "node:test";
import { AccessRequest, ALLBlue, CancelledError } from "@allbluex/node";

const fixture = process.env.ALLBLUE_PAIRING_FIXTURE === "1";
const target = { transport: "classic", deviceId: "00:11:22:33:44:55", rfcommChannel: 3 };
const prompt = { kind: "confirm", deviceId: target.deviceId, passkey: 321456 };

test("Node pairs the exact target through a scoped asynchronous prompt", { skip: !fixture }, async () => {
  let count = 0;
  const request = AccessRequest.pair(target, { handler: async challenge => {
    count++;
    assert.deepEqual(challenge, prompt);
    return { decision: "accept" };
  } });
  assert.equal((await ALLBlue.accessStatus(request)).status, "pairingNeeded");
  assert.equal(count, 0);
  assert.deepEqual(await ALLBlue.requestAccess(request), { status: "ready", endpoint: target });
  assert.equal(count, 1);
  assert.equal((await ALLBlue.requestAccess(AccessRequest.pair(target, {
    handler: () => ({ decision: "reject" }),
  }))).status, "denied");
});

test("Node ignores late replies after timeout or AbortSignal cancellation", { skip: !fixture }, async () => {
  let release;
  const reply = new Promise(resolve => { release = resolve; });
  const result = await ALLBlue.requestAccess(AccessRequest.pair(target, {
    timeoutMs: 120,
    handler: () => reply,
  }));
  assert.equal(result.status, "timeout");
  release({ decision: "accept" });

  const controller = new AbortController();
  await assert.rejects(ALLBlue.requestAccess(AccessRequest.pair(target, {
    handler: () => { controller.abort(); return { decision: "accept" }; },
  }), { signal: controller.signal }), CancelledError);
});
