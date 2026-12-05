import assert from "node:assert/strict";
import test from "node:test";
import { AccessRequest, ALLBlue, CancelledError } from "@allbluex/node";

const fixture = process.env.USB_FIXTURE_ACCESS === "1";

test("Node native Access checks TCP readiness and rejects selection for a socket endpoint",
  { skip: fixture }, async () => {
    const target = { transport: "net", protocol: "tcp", host: "127.0.0.1", port: 1, nodelay: false };
    const request = AccessRequest.open(target);
    assert.deepEqual(await ALLBlue.accessStatus(request), { status: "ready", endpoint: target });
    assert.deepEqual(await ALLBlue.requestAccess(request), { status: "ready", endpoint: target });
    assert.equal((await ALLBlue.requestAccess(AccessRequest.select(target))).status, "unsupported");
    await assert.rejects(ALLBlue.requestAccess(request, { signal: AbortSignal.abort() }), CancelledError);
  });

test("Node native Access prepares the exact hosted USB attachment",
  { skip: !fixture }, async () => {
    const discovery = AccessRequest.discover("usb");
    assert.deepEqual(await ALLBlue.accessStatus(discovery), { status: "ready", endpoint: undefined });
    assert.deepEqual(await ALLBlue.requestAccess(discovery), { status: "ready", endpoint: undefined });
    const devices = await ALLBlue.devices({ transport: "usb" });
    assert.equal(devices.length, 2);
    for (const tag of ["A", "B"]) {
      const id = "attachment-" + tag.toLowerCase();
      const target = devices.find(device => device.id === id).toEndpoint();
      const request = AccessRequest.open(target);
      assert.equal((await ALLBlue.accessStatus(request)).status, "permissionNeeded");
      const outcome = await ALLBlue.requestAccess(request);
      const failure = process.env.USB_FIXTURE_REPLY;
      if (failure) {
        assert.equal(outcome.status, failure);
        assert.equal(outcome.endpoint, undefined);
        assert.equal((await ALLBlue.accessStatus(request)).status, "permissionNeeded");
        continue;
      }

      assert.deepEqual(outcome, { status: "ready", endpoint: target });
      const channel = await ALLBlue.open(outcome.endpoint, { interactive: false });
      try {
        await channel.write(Uint8Array.of(0x53));
        assert.deepEqual(await channel.readExact(1, { timeoutMs: 1000 }), Uint8Array.of(tag.charCodeAt(0)));
      } finally {
        await channel.close();
      }
      assert.equal((await ALLBlue.accessStatus(request)).status, tag === "A" ? "unavailable" : "ready");
    }
  });


test("Node routes targetless Local Network Access through the native addon", { skip: fixture }, async () => {
  const request = AccessRequest.localNetwork();
  assert.deepEqual(await ALLBlue.accessStatus(request), { status: "unsupported" });
  assert.deepEqual(await ALLBlue.requestAccess(request), { status: "unsupported" });
});


test("Node queries the loaded transport mask synchronously", { skip: fixture }, async () => {
  const available = ALLBlue.supportedTransports();
  assert.ok(available instanceof Set);
  assert.equal(available.has("all"), false);
  assert.equal(ALLBlue.supportsTransport("all"), available.size !== 0);
  for (const transport of available) assert.equal(ALLBlue.supportsTransport(transport), true);
  const expected = process.env.ALLBLUE_TEST_TRANSPORTS;
  if (expected !== undefined) assert.deepEqual([...available], expected.split(",").filter(Boolean));
  if (expected === "ble,classic,net") {
    const result = await ALLBlue.accessStatus(AccessRequest.discover("usb"));
    assert.equal(result.status, "unsupported");
    assert.match(result.message, /not included in this ALLBlue build \(available: ble, classic, net\)/);
    assert.ok((await ALLBlue.devices()).every(row => available.has(row.transport)));
  }
});
