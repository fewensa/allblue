import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:net";
import test from "node:test";
import { ALLBlue, InvalidArgumentError, UnsupportedError, openCustomLoopback } from "@allbluex/node";

for (const host of ["127.0.0.1", "::1"]) {
  test("TCP socket observations on " + host, async t => {
    const server = createServer();
    try {
      server.listen(0, host);
      await once(server, "listening");
    } catch (error) {
      if (host === "::1" && ["EAFNOSUPPORT", "EADDRNOTAVAIL"].includes(error.code)) {
        t.skip(error.message);
        return;
      }
      throw error;
    }
    t.after(() => server.close());
    const accepted = once(server, "connection");
    await using channel = await ALLBlue.open({
      transport: "net", protocol: "tcp", host, port: server.address().port, bind: { localIp: host },
    });
    const [peer] = await accepted;
    t.after(() => peer.destroy());
    const expected = { localIp: peer.remoteAddress, localPort: peer.remotePort,
      remoteIp: peer.localAddress, remotePort: peer.localPort };
    assert.deepEqual(await channel.netInfo(), expected);
    await channel.close();
    assert.deepEqual(await channel.netInfo(), expected);
  });
}

test("metadata reports unsupported on a custom channel", async () => {
  await using channel = await openCustomLoopback();
  await assert.rejects(channel.netInfo(), UnsupportedError);
});

test("native TCP and UDP receive both hotspot configuration and explicit binding", async () => {
  const wifi = { ssid: { kind: "exact", value: "Printer" } };
  for (const endpoint of [
    { protocol: "tcp", host: "127.0.0.1", port: 9100 },
    { protocol: "udp", remoteHost: "127.0.0.1", remotePort: 9101 },
  ]) {
    await assert.rejects(ALLBlue.open({ transport: "net", ...endpoint, wifi, bind: { localIp: "127.0.0.1" } }), InvalidArgumentError);
  }
});
