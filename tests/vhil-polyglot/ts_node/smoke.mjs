import assert from "node:assert/strict";
import { ALLBlue, writeModes } from "../../../ts/packages/node/build/index.mjs";
import { ALLBlueHidDevice } from "../../../ts/packages/hid/build/index.mjs";

async function bus(kind) {
  const env = process.env;
  if (kind === "hid") {
    const devices = await ALLBlueHidDevice.devices(d =>
      d.vid === Number(env.VHIL_HID_VID) && d.pid === Number(env.VHIL_HID_PID));
    assert.equal(devices.length, 1);
    await using dev = await ALLBlueHidDevice.open(devices[0]);
    const data = new Uint8Array(64).fill(0x53);
    await dev.writeOutputReport(0, data);
    const reply = await dev.readInputReport(64, { timeoutMs: 5000 });
    assert.equal(reply.reportId, 0);
    assert.deepEqual(reply.data, data);
    return;
  }
  const ep = kind === "ble" ? { transport: "ble", deviceId: env.VHIL_BLE_ADDR } :
    kind === "spp" ? { transport: "classic", deviceId: env.VHIL_SPP_ADDR, secure: false,
      ...(env.VHIL_RFCOMM_CHANNEL && { rfcommChannel: Number(env.VHIL_RFCOMM_CHANNEL) }) } :
    { transport: "usb", vid: Number(env.VHIL_USB_VID), pid: Number(env.VHIL_USB_PID) };
  await using ch = await ALLBlue.open(ep);
  const data = Uint8Array.of(0, 83, 255);
  await ch.write(data, { mode: kind === "ble" ? "ivt-ff03" : "default" });
  assert.deepEqual(await ch.readExact(3, { timeoutMs: 5000 }), data);
}

if (process.env.VHIL_CASE !== "serial") {
  await bus(process.env.VHIL_CASE);
} else {
  await serial();
}

async function serial() {
  const filter = device => {
    assert.equal(device.toEndpoint().transport, "serial");
    return false;
  };
  assert.deepEqual(await ALLBlue.devices({ transport: "serial", filter }), []);
  await ALLBlue.discover({ transport: "serial", filter }).cancel();
  assert.deepEqual(await ALLBlueHidDevice.devices({ filter: () => false }), []);
  await using ch = await ALLBlue.open({ transport: "serial", path: process.env.VHIL_PTY_PATH,
    baudRate: 115200, dataBits: 8, stopBits: 1, parity: "none", flowControl: "none" });
  assert.equal(ch.state, "connected");
  assert.ok(ch.maxPacketSize > 0);
  const watch = ch.watch().getReader();
  const states = ch.watchState().getReader();
  try {
    await ch.write(Uint8Array.of(0xa5));
    assert.deepEqual((await watch.read()).value, Uint8Array.of(0xa5));
    await ch.clearReadBuffer();
    assert.equal((await ch.tryRead()).length, 0);
    assert.equal(writeModes["custom-flow"], 1000);
    await ch.setCustomFlow({ initialCredits: 256, initialMtu: 64, parsePacket: () => ({}) });
    const payload = Uint8Array.from({ length: 256 }, (_, i) => i);
    await ch.write(payload, { mode: "custom-flow" });
    const first = await ch.read(1, { timeoutMs: 5000 });
    assert.equal(first.length, 1);
    assert.deepEqual([...first, ...await ch.readExact(255, { timeoutMs: 5000 })], [...payload]);
    const copy = [];
    while (copy.length < 256) copy.push(...(await watch.read()).value);
    assert.deepEqual(copy, [...payload]);
  } finally {
    await watch.cancel();
    await states.cancel();
  }
}
