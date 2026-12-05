import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, AccessRequest } from "@allbluex/web";

function host(t, api) {
  const original = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: api });
  t.after(() => original ? Object.defineProperty(globalThis, "navigator", original) : delete globalThis.navigator);
}

for (const transport of ["usb", "ble", "serial"]) {
  test(transport + " starts selection synchronously and never substitutes another granted unit", async t => {
    const make = id => ({ id, vendorId: 7, productId: 8, getInfo: () => ({ usbVendorId: 7, usbProductId: 8 }),
      async open() {}, gatt: { async connect() {} } });
    const first = make("one"), second = make("two");
    let grants = [first, second];
    let prompts = 0;
    async function choose() { prompts++; return second; }
    const list = async () => grants;
    host(t, { usb: { requestDevice: choose, getDevices: list }, bluetooth: { requestDevice: choose, getDevices: list },
      serial: { requestPort: choose, getPorts: list } });
    const selection = AccessRequest.select({ transport, ...(transport === "ble" ? {} : { vid: 7, pid: 8 }) });
    assert.equal((await ALLBlue.accessStatus(selection)).status, "selectionNeeded");
    assert.equal(prompts, 0);
    const pending = ALLBlue.requestAccess(selection);
    assert.equal(prompts, 1);
    const selected = await pending;
    assert.equal(selected.status, "ready");
    assert.equal(selected.endpoint.device ?? selected.endpoint.port, second);
    const exact = { ...selected.endpoint };
    delete exact.device; delete exact.port;
    assert.equal((await ALLBlue.accessStatus(AccessRequest.open(exact))).status, "ready");
    grants = [first];
    assert.equal((await ALLBlue.accessStatus(AccessRequest.open(selected.endpoint))).status, "unavailable");
    assert.equal((await ALLBlue.accessStatus(AccessRequest.open(exact))).status, "unavailable");
    await assert.rejects(ALLBlue.open(exact, { interactive: true }), /unavailable/);
    assert.equal(prompts, 1);
  });
}

test("late chooser completion after cancellation cannot open a port", async t => {
  let complete;
  let opens = 0;
  host(t, { serial: { requestPort: () => new Promise(resolve => { complete = resolve; }) } });
  const ac = new AbortController();
  const result = ALLBlue.open({ transport: "serial" }, { interactive: true, signal: ac.signal });
  ac.abort();
  complete({ getInfo() { return {}; }, async open() { opens++; } });
  await assert.rejects(result, /abort/i);
  assert.equal(opens, 0);
});

for (const [error, status] of [["NotAllowedError", "denied"], ["NotFoundError", "cancelled"], ["TimeoutError", "timeout"]]) {
  test("chooser " + error, async t => {
    host(t, { usb: { async requestDevice() { throw new DOMException(error, error); } } });
    assert.equal((await ALLBlue.requestAccess(AccessRequest.select({ transport: "usb" }))).status, status);
    assert.equal((await ALLBlue.accessStatus(AccessRequest.pair({ transport: "classic", deviceId: "x" }))).status, "unsupported");
  });
}


test("Web Local Network Access does not consult the hardware host", async t => {
  host(t, new Proxy({}, { get() { throw new Error("Unexpected hardware access"); } }));
  const request = AccessRequest.localNetwork();
  assert.deepEqual(await ALLBlue.accessStatus(request), { status: "unsupported" });
  assert.deepEqual(await ALLBlue.requestAccess(request), { status: "unsupported" });
});
