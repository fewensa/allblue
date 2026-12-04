import assert from "node:assert/strict";
import test from "node:test";
import { ALLBlueHidDevice as NodeHid, HidInvalidArgumentError, HidIoError, HidNotFoundError } from "../build/index.mjs";
import { ALLBlueHidDevice as WebHid } from "../build/web/index.web.js";

const retry = { maxAttempts: 2, delayMs: 1, timeoutMs: 1000 };

test("Node HID validates retry and opens only the supplied native collection", { skip: process.platform !== "linux" }, async () => {
  await assert.rejects(NodeHid.open("missing-test-hid", { retry: { ...retry, maxAttempts: 0 } }), HidInvalidArgumentError);
  await assert.rejects(NodeHid.open("missing-test-hid", { retry }), HidNotFoundError);
  await assert.rejects(NodeHid.open("missing-test-hid", { retry, signal: AbortSignal.abort() }),
    error => error.name === "AbortError");
});

test("Node HID shares native discovery activity until the last scanner closes", { skip: process.platform !== "linux", timeout: 5000 }, async t => {
  const state = NodeHid.watchDiscoveryState().getReader();
  t.after(() => state.cancel());
  assert.equal((await state.read()).value, false);
  const a = NodeHid.discover().getReader();
  t.after(() => a.cancel());
  assert.equal((await state.read()).value, true);
  const b = NodeHid.discover().getReader();
  t.after(() => b.cancel());
  await new Promise(resolve => setImmediate(resolve));
  await a.cancel();
  assert.equal(await NodeHid.isDiscovering(), true);
  await b.cancel();
  assert.equal((await state.read()).value, false);
});

test("Node HID forwards terminal native discovery errors", {
  skip: process.env.ALLBLUE_HID_DISCOVERY_FAILURE_FIXTURE !== "1", timeout: 5000,
}, async () => {
  const scan = NodeHid.discover().getReader();
  await assert.rejects(scan.read(), error =>
    error instanceof HidIoError && error.message === "HID arrival monitor failed");
});

function setWebHost(t, hid) {
  const before = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { hid } });
  t.after(() => {
    if (before) Object.defineProperty(globalThis, "navigator", before);
    else delete globalThis.navigator;
  });
}

test("WebHID acquires from one chooser started during the user action", async t => {
  let active = true;
  let requests = 0;
  let attempts = 0;
  const device = {
    vendorId: 0x1209, productId: 3, opened: false, collections: [],
    async open() {
      if (++attempts === 1) throw new DOMException("busy", "BusyError");
      this.opened = true;
    },
    async close() { this.opened = false; },
    addEventListener() {},
    removeEventListener() {},
  };
  setWebHost(t, {
    async getDevices() { return []; },
    async requestDevice() {
      assert.equal(active, true);
      requests++;
      return [device];
    },
  });
  const result = WebHid.open("template", { interactive: true, retry });
  active = false;
  await using selected = await result;
  assert.equal(requests, 1);
  assert.equal(attempts, 2);
});

test("WebHID shares an arrival listener and does not reopen a pending chooser", { timeout: 5000 }, async t => {
  const events = new Set();
  let requests = 0;
  let resolveChooser;
  const chooser = new Promise(resolve => { resolveChooser = resolve; });
  setWebHost(t, {
    async getDevices() { return []; },
    requestDevice() { requests++; return chooser; },
    addEventListener(kind, listener) { if (kind === "connect") events.add(listener); },
    removeEventListener(kind, listener) { if (kind === "connect") events.delete(listener); },
  });
  const activity = WebHid.watchDiscoveryState().getReader();
  t.after(() => activity.cancel());
  assert.equal((await activity.read()).value, false);
  const a = WebHid.discover().getReader();
  const b = WebHid.discover().getReader();
  assert.equal((await activity.read()).value, true);
  assert.equal(events.size, 1);
  await a.cancel();
  assert.equal(await WebHid.isDiscovering(), true);
  await b.cancel();
  assert.equal((await activity.read()).value, false);
  assert.equal(events.size, 0);

  const first = WebHid.discover({ interactive: true }).getReader();
  assert.equal((await activity.read()).value, true);
  await first.cancel();
  assert.equal((await activity.read()).value, false);
  const next = WebHid.discover({ interactive: true }).getReader();
  assert.equal((await activity.read()).value, true);
  assert.equal(requests, 1);
  resolveChooser([{ vendorId: 0x1209, productId: 4, collections: [] }]);
  assert.equal((await next.read()).value.pid, 4);
  assert.equal((await next.read()).done, true);
  assert.equal((await activity.read()).value, false);
});
