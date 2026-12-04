import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { ALLBlue, configureWasm } from "../build/esm/index.js";
configureWasm(await readFile(new URL("../../../../rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm", import.meta.url)));

const retry = { maxAttempts: 2, delayMs: 0, timeoutMs: 1000 };
function usb(t, open) {
  const ops = { choices: 0, opens: 0, closes: 0 };
  const alternate = { alternateSetting: 0, interfaceClass: 7,
    endpoints: [{ type: "bulk", direction: "out", endpointNumber: 1 }] };
  const device = {
    vendorId: 7, productId: 8, configuration: { interfaces: [{ interfaceNumber: 0, alternate, alternates: [alternate] }] },
    open() { return open(++ops.opens); }, async close() { ops.closes++; },
    async claimInterface() {}, async releaseInterface() {},
  };
  const prev = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: {
    usb: { async requestDevice() { ops.choices++; return device; }, async getDevices() { return [device]; } },
  } });
  t.after(() => prev ? Object.defineProperty(globalThis, "navigator", prev) : delete globalThis.navigator);
  return { ops, device };
}
const template = { transport: "usb", filters: [{ vendorId: 7 }], pullMode: true };

test("open retries the same selected device after a transient acquisition failure", async t => {
  const { ops } = usb(t, async attempt => {
    if (attempt === 1) throw new DOMException("Device busy", "BusyError");
  });
  const result = ALLBlue.open(template, { interactive: true, retry });
  assert.equal(ops.choices, 1);
  const channel = await result;
  await channel.close();
  assert.deepEqual(ops, { choices: 1, opens: 2, closes: 1 });
});

test("cancel while a host open is pending disposes late acquisition before reuse", async t => {
  let complete;
  let entered;
  const started = new Promise(resolve => { entered = resolve; });
  const { ops, device } = usb(t, () => { entered(); return new Promise(resolve => { complete = resolve; }); });
  const ac = new AbortController();
  const result = ALLBlue.open(template, { interactive: true, signal: ac.signal, retry });
  await started;
  ac.abort();
  await assert.rejects(result, { status: -11 });
  await assert.rejects(ALLBlue.open({ transport: "usb", device }, { retry }), { status: -8 });
  complete();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(ops, { choices: 1, opens: 1, closes: 1 });
});

test("total deadline bounds retry waits", async t => {
  const { ops } = usb(t, async () => { throw new DOMException("Busy", "BusyError"); });
  await assert.rejects(ALLBlue.open(template, { interactive: true, retry: { ...retry, delayMs: 500, timeoutMs: 20 } }), { status: -4 });
  assert.equal(ops.opens, 1);
});

for (const name of ["NotAllowedError", "NotFoundError", "NotSupportedError", "NetworkError", "InvalidStateError"]) {
  test("terminal host " + name + " opens once", async t => {
    const { ops } = usb(t, async () => { throw new DOMException(name, name); });
    await assert.rejects(ALLBlue.open(template, { interactive: true, retry }));
    assert.equal(ops.opens, 1);
  });
}
test("invalid policy is rejected before asking the user", async t => {
  const { ops } = usb(t, async () => {});
  for (const invalid of [{ maxAttempts: 0 }, { delayMs: -1 }, { timeoutMs: 0 }, { maxAttempts: 1.5 }]) {
    await assert.rejects(ALLBlue.open(template, { interactive: true, retry: { ...retry, ...invalid } }), { status: -1 });
  }
  assert.equal(ops.choices, 0);
});
test("transport timeout wins before the retry budget and late success is closed", async t => {
  let complete;
  const { ops } = usb(t, () => new Promise(resolve => { complete = resolve; }));
  await assert.rejects(ALLBlue.open({ ...template, openTimeoutMs: 20 }, { interactive: true, retry }), { status: -4 });
  complete();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(ops, { choices: 1, opens: 1, closes: 1 });
});
test("the default attempts once, and abort during a delay prevents another attempt", async t => {
  let started;
  const first = new Promise(resolve => { started = resolve; });
  const { ops } = usb(t, async () => { started(); throw new DOMException("Device busy", "BusyError"); });
  await assert.rejects(ALLBlue.open(template, { interactive: true }), { status: -8 });
  const ac = new AbortController();
  const work = ALLBlue.open(template, { interactive: true, signal: ac.signal, retry: { ...retry, delayMs: 500 } });
  await first;
  await new Promise(resolve => setImmediate(resolve));
  ac.abort();
  await assert.rejects(work, { status: -11 });
  assert.equal(ops.opens, 2);
});
