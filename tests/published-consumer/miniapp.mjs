import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { ALLBlue, createMiniAppALLBlue } from "allbluex/miniapp";
import * as standalone from "@allbluex/miniapp";
import { fixture as bleHost } from "./host.mjs";
import { fixture as socketHost, bytes, message } from "./net-host.mjs";

assert.equal(ALLBlue, standalone.ALLBlue);
const require = createRequire(import.meta.url);
assert.equal(require("allbluex/miniapp").ALLBlue, require("@allbluex/miniapp").ALLBlue);
assert.ok(!Object.keys(require.cache).some(path => /node_modules[/\\]@allbluex[/\\](node|web)[/\\]/.test(path)));
async function exchangeTcp(sdk, tcp) {
  const ch = await sdk.open({ transport: "net", protocol: "tcp", host: "fixture.test", port: 9000 });
  const socket = tcp.at(-1);
  try {
    await ch.write(bytes(0x41));
    assert.deepEqual(socket.writes, [bytes(0x41)]);
    socket.emit("Message", message(0x42));
    assert.deepEqual(await ch.readExact(1, { timeoutMs: 5000 }), bytes(0x42));
  } finally {
    await ch.close();
  }
  assert.equal(socket.closes, 1);
}

async function exchangeBle(sdk, host) {
  const ch = await sdk.open({ transport: "ble", deviceId: "printer", writeMode: "chunked" });
  try {
    await ch.write(bytes(0x41));
    assert.deepEqual(new Uint8Array(host.named("writeBLECharacteristicValue").at(-1).value), bytes(0x41));
    host.packet("FF01", [0x42]);
    assert.deepEqual(await ch.readExact(1, { timeoutMs: 5000 }), bytes(0x42));
  } finally {
    await ch.close();
  }
  assert.equal(host.named("closeBLEConnection").at(-1).deviceId, "printer");
}

const profiles = [];
for (const framework of ["wx", "uni", "Taro"]) {
  for (const platform of ["android", "ios"]) {
    const ble = bleHost({ platform });
    const sockets = socketHost();
    const api = { ...ble.api, ...sockets.api };
    globalThis[framework] = api;
    try {
      for (const sdk of [ALLBlue, createMiniAppALLBlue({ api })]) {
        await exchangeTcp(sdk, sockets.tcp);
        await exchangeBle(sdk, ble);
      }
      profiles.push({ framework, simulatedPlatform: api.getDeviceInfo().platform,
        availableMethods: Object.keys(api).sort(), transports: ["ble", "tcp"],
        entryPoints: ["default", "injected"] });
    } finally {
      delete globalThis[framework];
    }
  }
}
await writeFile("miniapp-hosts.json", JSON.stringify(profiles, null, 2) + "\n");
