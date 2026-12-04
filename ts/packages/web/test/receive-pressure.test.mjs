import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import {
  ALLBlue, configureWasm, DisconnectedError, FSC_SERVICE_UUID, FSC_WRITE_UUID,
} from "../build/esm/index.js";

const wasm = new URL("../../../../rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm", import.meta.url);
configureWasm(await readFile(wasm));

function navigatorFor(t, navigator) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: navigator });
  t.after(() => previous ? Object.defineProperty(globalThis, "navigator", previous) : delete globalThis.navigator);
}

function serialHost(t) {
  let input;
  let closes = 0;
  const closed = Promise.withResolvers();
  const serial = new EventTarget();
  const port = {
    readable: new ReadableStream({ start(controller) { input = controller; } }),
    writable: new WritableStream(),
    async open() {},
    async close() { closes++; closed.resolve(); },
  };
  navigatorFor(t, { serial });
  return {
    endpoint: { transport: "serial", port },
    send: bytes => input.enqueue(bytes),
    end: () => input.close(),
    detach: () => serial.dispatchEvent(Object.defineProperty(new Event("disconnect"), "target", { value: port })),
    closed: closed.promise,
    reason: "unknown",
    assertClosed() {
      assert.equal(closes, 1);
      assert.equal(port.readable.locked, false);
      assert.equal(port.writable.locked, false);
    },
  };
}

function bluetoothHost(t) {
  let stops = 0;
  const characteristic = Object.assign(new EventTarget(), {
    uuid: FSC_WRITE_UUID,
    async startNotifications() { return this; },
    async stopNotifications() { stops++; return this; },
  });
  const service = { uuid: FSC_SERVICE_UUID, async getCharacteristic() { return characteristic; } };
  const gatt = {
    connected: false,
    async connect() { this.connected = true; return this; },
    async getPrimaryService() { return service; },
    disconnect() { this.connected = false; },
  };
  const device = Object.assign(new EventTarget(), { id: "ble-receiver", gatt });
  navigatorFor(t, { bluetooth: {} });
  return {
    endpoint: { transport: "ble", device, profile: "custom",
      serviceUuid: FSC_SERVICE_UUID, writeUuid: FSC_WRITE_UUID, notifyUuid: FSC_WRITE_UUID },
    send(bytes) {
      characteristic.value = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      characteristic.dispatchEvent(new Event("characteristicvaluechanged"));
    },
    end() {
      gatt.disconnect();
      device.dispatchEvent(new Event("gattserverdisconnected"));
    },
    mayDeliverLate: true,
    reason: "bluetoothLinkLost",
    assertClosed() { assert.equal(stops, 1); },
  };
}

function usbHost(t) {
  let deliver;
  let releases = 0, closes = 0;
  const alternate = {
    alternateSetting: 0, interfaceClass: 7,
    endpoints: [
      { type: "bulk", direction: "out", endpointNumber: 1 },
      { type: "bulk", direction: "in", endpointNumber: 2 },
    ],
  };
  const device = {
    vendorId: 7, productId: 8, opened: true,
    configuration: { interfaces: [{ interfaceNumber: 0, alternate, alternates: [alternate] }] },
    async open() {},
    async claimInterface() {},
    async releaseInterface() { releases++; },
    async close() { closes++; },
    transferIn() { return new Promise(resolve => { deliver = resolve; }); },
  };
  const usb = new EventTarget();
  navigatorFor(t, { usb });
  return {
    endpoint: { transport: "usb", device },
    send: bytes => deliver({ status: "ok", data: new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength) }),
    end: () => usb.dispatchEvent(Object.assign(new Event("disconnect"), { device })),
    mayDeliverLate: true,
    reason: "deviceRemoved",
    assertClosed() {
      assert.equal(releases, 1);
      assert.equal(closes, 1);
    },
  };
}

for (const [name, createHost] of [["Serial", serialHost], ["Bluetooth", bluetoothHost], ["USB", usbHost]]) {
  test(`Web ${name} delivers sustained watch data and bounds paused watchers`, { timeout: 5000 }, async t => {
    const host = createHost(t);
    await using channel = await ALLBlue.open({ ...host.endpoint, ringCapacity: 32 });
    const initial = Uint8Array.of(3, 2, 1);
    const first = channel.readExact(initial.length);
    host.send(initial);
    assert.deepEqual(await first, initial);

    const fast = channel.watch().getReader();
    const paused = channel.watch({ queueCapacity: 96 }).getReader();
    const states = channel.watchState().getReader();
    const payload = Uint8Array.from({ length: 8192 }, (_, index) => index % 251);
    for (let offset = 0; offset < payload.length; offset += 256) {
      const expected = payload.slice(offset, offset + 256);
      const next = fast.read();
      host.send(expected);
      assert.deepEqual((await next).value, expected);
    }
    assert.deepEqual(await channel.tryRead(), payload.slice(-32));

    const mixed = Uint8Array.of(5, 4, 3, 2, 1);
    const pull = channel.readExact(mixed.length);
    const watch = fast.read();
    host.send(mixed);
    assert.deepEqual(await pull, mixed);
    assert.deepEqual((await watch).value, mixed);

    const extra = Uint8Array.of(9, 8, 7, 6);
    host.send(extra);
    assert.deepEqual((await fast.read()).value, extra);
    await channel.clearReadBuffer();
    assert.equal((await channel.tryRead()).length, 0);

    const waitingRead = assert.rejects(channel.read(1), DisconnectedError);
    const waitingWatch = fast.read();
    host.end();
    assert.deepEqual(await states.read(), { done: false, value: "disconnected" });
    assert.equal(channel.disconnectReason?.kind, host.reason);
    await waitingRead;
    assert.equal((await waitingWatch).done, true);
    assert.equal((await states.read()).done, true);
    if (host.mayDeliverLate) {
      host.send(Uint8Array.of(255));
      await Promise.resolve();
      assert.equal((await channel.tryRead()).length, 0);
    }
    await channel.close();
    host.assertClosed();
    assert.equal(channel.disconnectReason?.kind, host.reason);

    const retained = [];
    for (;;) {
      const { value, done } = await paused.read();
      if (done) break;
      retained.push(...value);
    }
    assert.equal(retained.length, 96);
    assert.deepEqual(retained, [...payload.slice(-(96 - mixed.length - extra.length)), ...mixed, ...extra]);
  });
}

test("Web Serial detach closes the host port before explicit channel close", { timeout: 5000 }, async t => {
  const host = serialHost(t);
  await using channel = await ALLBlue.open(host.endpoint);
  const states = channel.watchState().getReader();
  host.detach();
  assert.deepEqual(await states.read(), { done: false, value: "disconnected" });
  assert.equal(channel.disconnectReason?.kind, "deviceRemoved");
  await host.closed;
  host.assertClosed();
  await channel.close();
  host.assertClosed();
});
