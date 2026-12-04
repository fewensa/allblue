import assert from "node:assert/strict";
import { ALLBlue } from "../../ts/packages/node/build/index.mjs";

const rows = await ALLBlue.devices({transport: "usb"});
for (const tag of ["A", "B"]) {
  const endpoint = rows.find(row => row.id.includes(`&${tag.repeat(3)}&`)).toEndpoint();
  const channel = await ALLBlue.open(endpoint);
  try {
    await channel.write(Uint8Array.of(0x53));
    assert.deepEqual([...(await channel.readExact(1, {timeoutMs: 2000}))], [tag.charCodeAt(0)]);
  } finally { await channel.close(); }
  if (tag === "A") {
    await assert.rejects(async () => { const stale = await ALLBlue.open(endpoint); await stale.close(); },
      error => error.status === -2);
  }
}
