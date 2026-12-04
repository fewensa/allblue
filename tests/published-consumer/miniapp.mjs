import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { ALLBlue, createMiniAppALLBlue } from "allbluex/miniapp";
import * as standalone from "@allbluex/miniapp";
import { fixture, bytes, message } from "./net-host.mjs";

assert.equal(ALLBlue, standalone.ALLBlue);
const require = createRequire(import.meta.url);
assert.equal(require("allbluex/miniapp").ALLBlue, require("@allbluex/miniapp").ALLBlue);
assert.ok(!Object.keys(require.cache).some(path => /node_modules[/\\]@allbluex[/\\](node|web)[/\\]/.test(path)));
for (const namespace of ["wx", "uni", "Taro"]) {
  const { api, tcp } = fixture();
  globalThis[namespace] = api;
  try {
    for (const entry of [ALLBlue, createMiniAppALLBlue({ api })]) {
      const channel = await entry.open({ transport: "net", protocol: "tcp", host: "fixture.test", port: 9000 });
      const socket = tcp.at(-1);
      try {
        await channel.write(bytes(0x41));
        assert.deepEqual(socket.writes, [bytes(0x41)]);
        socket.emit("Message", message(0x42));
        assert.deepEqual(await channel.readExact(1, { timeoutMs: 5000 }), bytes(0x42));
      } finally {
        await channel.close();
      }
      assert.equal(socket.closes, 1);
    }
    console.log(JSON.stringify({ framework: namespace, hostMethods: Object.keys(api), fixture: "mocked" }));
  } finally {
    delete globalThis[namespace];
  }
}
