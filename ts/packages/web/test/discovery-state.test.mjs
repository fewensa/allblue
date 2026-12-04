import test from "node:test";
import assert from "node:assert/strict";
import { ALLBlue, AccessRequest, UnsupportedError } from "../build/esm/index.js";
const tick = () => new Promise(resolve => setImmediate(resolve));
function host(t, api) {
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: api });
  t.after(() => descriptor ? Object.defineProperty(globalThis, "navigator", descriptor) : delete globalThis.navigator);
}
function monitor(snapshot) {
  const listeners = new Set();
  return { ...snapshot, listeners, adds: 0, removes: 0,
    addEventListener(_type, fn) { this.adds++; listeners.add(fn); },
    removeEventListener(_type, fn) { this.removes++; listeners.delete(fn); },
    emit(event) { for (const fn of listeners) fn(event); } };
}
test("USB and serial share listeners across aggregate demand with per-subscriber filters", async t => {
  const usb = monitor({ getDevices: async () => [] }), serial = monitor({ getPorts: async () => [] });
  host(t, { usb, serial });
  const state = ALLBlue.watchDiscoveryState("all").getReader();
  assert.equal((await state.read()).value, false);
  await ALLBlue.devices({ transport: "usb" });
  assert.equal(ALLBlue.isDiscovering("all"), false);
  const a = ALLBlue.discover().getReader();
  const b = ALLBlue.discover({ transport: "usb", filter: d => d.detail.vid === 4 }).getReader();
  assert.equal((await state.read()).value, true);
  assert.equal(usb.adds, 1);
  assert.equal(serial.adds, 1);
  const late = ALLBlue.watchDiscoveryState("usb").getReader();
  assert.equal((await late.read()).value, true);
  usb.emit({ device: { vendorId: 3, productId: 2 } });
  usb.emit({ device: { vendorId: 4, productId: 2 } });
  assert.equal((await a.read()).value.detail.vid, 3);
  assert.equal((await b.read()).value.detail.vid, 4);
  await a.cancel();
  assert.equal(usb.removes, 0);
  assert.equal(serial.removes, 1);
  assert.equal(ALLBlue.isDiscovering("all"), true);
  await b.cancel();
  assert.equal(usb.removes, 1);
  assert.equal((await late.read()).value, false);
  assert.equal((await state.read()).value, false);
  await Promise.all([state.cancel(),late.cancel()]);
});

test("advertisement observation waits for host acknowledgement and ignores late startup", async t => {
  let starts = 0, ready, scope;
  const device = Object.assign(new EventTarget(), { id: "ble-one",
    watchAdvertisements({signal}) { starts++; scope = signal; return new Promise(r => {ready = r;}); } });
  host(t, { bluetooth: { getDevices: async () => [device] } });
  const a = ALLBlue.discover({ transport: "ble" }).getReader();
  const b = ALLBlue.discover({ transport: "ble" }).getReader();
  await Promise.all([a.read(), b.read()]);
  assert.equal(starts, 1);
  assert.equal(ALLBlue.isDiscovering("ble"), false);
  await a.cancel();
  ready();
  await tick();
  assert.equal(ALLBlue.isDiscovering("ble"), true);
  await b.cancel();
  assert.equal(scope.aborted, true);
  assert.equal(ALLBlue.isDiscovering("ble"), false);
  const c = ALLBlue.discover({ transport: "ble" }).getReader();
  await c.read();
  await c.cancel();
  ready();
  await tick();
  assert.equal(ALLBlue.isDiscovering("ble"), false);
});

test("snapshot-only transport and denied advertisement starts never become active", async t => {
  const device = Object.assign(new EventTarget(), { id: "ble-two" });
  host(t, { bluetooth: { getDevices: async () => [device] } });
  const reader = ALLBlue.discover({ transport: "ble" }).getReader();
  await reader.read();
  await assert.rejects(reader.read(), UnsupportedError);
  assert.throws(() => ALLBlue.isDiscovering("ble"), UnsupportedError);
  device.watchAdvertisements = () => Promise.reject(new Error("host denied advertising"));
  const failed = ALLBlue.discover({ transport: "ble" }).getReader();
  await failed.read();
  await assert.rejects(failed.read(), /denied advertising/);
  assert.equal(ALLBlue.isDiscovering("ble"), false);
  assert.throws(() => ALLBlue.isDiscovering("classic"), UnsupportedError);
});

test("only interactive discovery accounts for a browser chooser", async t => {
  let count = 0, choose;
  const port = { getInfo: () => ({}), open() {} };
  host(t, { serial: { requestPort() { count++; return new Promise(r => { choose = r; }); } } });
  const explicit = ALLBlue.requestAccess(AccessRequest.select({ transport: "serial" }));
  assert.equal(count, 1);
  assert.equal(ALLBlue.isDiscovering("serial"), false);
  choose(port);
  assert.equal((await explicit).status, "ready");
  const a = ALLBlue.discover({ transport: "serial", interactive: true }).getReader();
  const b = ALLBlue.discover({ transport: "serial", interactive: true }).getReader();
  assert.equal(count, 2);
  assert.equal(ALLBlue.isDiscovering("serial"), true);
  await a.cancel();
  choose(port);
  assert.equal((await b.read()).value.toEndpoint().port, port);
  assert.equal((await b.read()).done, true);
  assert.equal(ALLBlue.isDiscovering("serial"), false);
  const abort = new AbortController();
  abort.abort();
  const cancelled = ALLBlue.discover({ transport: "serial", interactive: true, signal: abort.signal }).getReader();
  assert.equal((await cancelled.read()).done, true);
  assert.equal(count, 2);
});
