import assert from "node:assert/strict";
import { ALLBlue } from "allbluex";

const channel = await ALLBlue.open({
  transport: "net", protocol: "tcp", host: "127.0.0.1", port: Number(process.env.TCP_PORT),
});
try {
  await channel.write(Uint8Array.of(0x41));
  assert.deepEqual(await channel.readExact(1, { timeoutMs: 5000 }), Uint8Array.of(0x42));
} finally {
  await channel.close();
}
