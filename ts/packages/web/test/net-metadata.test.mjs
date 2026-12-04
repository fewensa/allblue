import assert from "node:assert/strict";
import test from "node:test";
import { ALLBlue, UnsupportedError } from "@allbluex/web";

test("the browser cannot open raw TCP to observe socket addresses", async () => {
  await assert.rejects(ALLBlue.open({
    transport: "net", protocol: "tcp", host: "127.0.0.1", port: 9100,
  }), UnsupportedError);
});

test("browser hotspot TCP and UDP report missing raw socket and network selection APIs", async () => {
  const wifi = { ssid: "Printer" };
  for (const endpoint of [
    { protocol: "tcp", host: "127.0.0.1", port: 9100 },
    { protocol: "udp", remoteHost: "127.0.0.1", remotePort: 9101 },
  ]) {
    await assert.rejects(ALLBlue.open({ transport: "net", ...endpoint, wifi }, { interactive: true }), UnsupportedError);
  }
});

test("the browser reports raw network discovery and interfaces as unsupported", async () => {
  await assert.rejects(ALLBlue.net.interfaces(), UnsupportedError);
  const reader = ALLBlue.discover({ net: { udpProbes: [] } }).getReader();
  await assert.rejects(reader.read(), UnsupportedError);
});
