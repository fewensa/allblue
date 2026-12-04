import assert from "node:assert/strict";
import test from "node:test";
import { ALLBlue, UnsupportedError } from "@allbluex/node";

test("desktop native picker reports unsupported; non-Apple observation is unsupported", { skip: !!process.env.ALLBLUE_MFI_FIXTURE }, async () => {
  await assert.rejects(ALLBlue.classic.showAccessoryPicker(), UnsupportedError);
  if (process.platform !== "darwin") {
    await assert.rejects(ALLBlue.classic.watchAccessories().getReader().read(), UnsupportedError);
  }
});

test("MFi fixture preserves cancellation, device/protocol, I/O and observer cleanup",
    { skip: !process.env.ALLBLUE_MFI_FIXTURE }, async () => {
  const events = ALLBlue.classic.watchAccessories().getReader();
  try {
    const { value: attached } = await events.read();
    assert.equal(attached.attached, true);
    await assert.rejects(ALLBlue.classic.showAccessoryPicker(), error => error.code === -11 || error.status === -11);
    await ALLBlue.classic.showAccessoryPicker();
    const [selected] = await ALLBlue.devices({ transport: "classic" });
    assert.equal(selected.id, attached.device.id);
    const [mfiProtocol] = selected.detail.mfiProtocols;
    assert.equal(mfiProtocol, "com.example.meter");
    const channel = await ALLBlue.open({ transport: "classic", deviceId: selected.id, mfiProtocol });
    try {
      await channel.write(Uint8Array.of(0x41));
      assert.deepEqual(await channel.readExact(1, { timeoutMs: 1000 }), Uint8Array.of(0x41));
    } finally { await channel.close(); }
    const { value: removed } = await events.read();
    assert.equal(removed.attached, false);
    assert.equal(removed.device.id, selected.id);
  } finally { await events.cancel(); }
  const again = ALLBlue.classic.watchAccessories().getReader();
  try { assert.equal((await again.read()).value.attached, true); } finally { await again.cancel(); }
});
