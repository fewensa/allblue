import assert from "node:assert/strict";
import test from "node:test";
import { HidPacketTooBigError } from "./hid_types.js";
import { ALLBlueHidDevice } from "./web_hid_device.js";

test("short reads retain the complete input report for retry", async () => {
  const descriptor = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  const device = Object.assign(new EventTarget(), {
    opened: true, vendorId: 1, productId: 2, async close() {},
  });
  const hid = { getDevices: async () => [device] };
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { hid } });
  try {
    const [info] = await ALLBlueHidDevice.devices();
    const channel = await ALLBlueHidDevice.open(info!);
    try {
      device.dispatchEvent(Object.assign(new Event("inputreport"), {
        reportId: 3, data: new DataView(new Uint8Array([5, 6]).buffer),
      }));
      await assert.rejects(channel.readInputReport(1), (error: unknown) =>
        error instanceof HidPacketTooBigError && error.status === -6);
      assert.deepEqual(await channel.readInputReport(2, { timeoutMs: 0 }), {
        reportId: 3, data: new Uint8Array([5, 6]),
      });
    } finally {
      await channel.close();
    }
  } finally {
    if (descriptor) Object.defineProperty(globalThis, "navigator", descriptor);
    else Reflect.deleteProperty(globalThis, "navigator");
  }
});
