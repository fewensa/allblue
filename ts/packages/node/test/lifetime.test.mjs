import assert from "node:assert/strict";
import { once } from "node:events";
import { Worker } from "node:worker_threads";
import test from "node:test";

test("worker exit drains forgotten channels before unloading the addon", async () => {
  const entry = new URL("../build/index.mjs", import.meta.url).href;
  const source = `
    import { openCustomLoopback } from ${JSON.stringify(entry)};
    const channel = await openCustomLoopback();
    await channel.setCustomFlow({ initialCredits: 1, parsePacket: () => ({ creditDelta: 1 }) });
    await channel.write(Uint8Array.of(42), { mode: "custom-flow" });
  `;
  for (let i = 0; i < 5; ++i) {
    const worker = new Worker(new URL("data:text/javascript," + encodeURIComponent(source)));
    const [code] = await once(worker, "exit");
    assert.equal(code, 0);
  }
});
