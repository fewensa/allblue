import assert from "node:assert/strict";
import { createSocket } from "node:dgram";
import { once } from "node:events";
import { createServer } from "node:net";
import test from "node:test";
import { ALLBlue } from "@allbluex/net";

const host = "127.0.0.1";
async function tcpPeer(t) {
  const server = createServer(socket => socket.pipe(socket));
  server.listen(0, host);
  await once(server, "listening");
  t.after(() => server.close());
  return server.address().port;
}
async function udpPeer(t) {
  const peer = createSocket("udp4");
  peer.bind(0, host);
  await once(peer, "listening");
  t.after(() => peer.close());
  return peer;
}

test("TCP loopback streams bytes through a native channel", async t => {
  const port = await tcpPeer(t);
  await using channel = await ALLBlue.open({ transport: "net", protocol: "tcp", host, port, nodelay: true });
  const payload = Uint8Array.of(0, 3, 255);
  await channel.write(payload);
  assert.deepEqual(await channel.readExact(payload.length, { timeoutMs: 2000 }), payload);
});

test("UDP loopback preserves datagram boundaries", async t => {
  const peer = await udpPeer(t);
  peer.on("message", (msg, from) => peer.send(msg, from.port, from.address));
  await using channel = await ALLBlue.open({ transport: "net", protocol: "udp", remoteHost: host, remotePort: peer.address().port });
  const reader = channel.watchPackets({ signal: AbortSignal.timeout(5000) }).getReader();
  try {
    for (const payload of [Uint8Array.of(0, 255), Uint8Array.of(5)]) {
      await channel.write(payload);
      assert.deepEqual((await reader.read()).value.data, payload);
    }
  } finally { await reader.cancel(); }
});

for (const protocol of ["tcp", "udp"]) {
  test(protocol + " discovery preserves the candidate endpoint and metadata", async t => {
    const payload = Uint8Array.of(0, 1, 200);
    const response = Uint8Array.of(200, 1, 0);
    const peer = protocol === "udp" ? await udpPeer(t) : undefined;
    const port = peer ? peer.address().port : await tcpPeer(t);
    peer?.on("message", (msg, from) => {
      assert.deepEqual(new Uint8Array(msg), payload);
      peer.send(response, from.port, from.address);
    });
    const reader = ALLBlue.discover({ transport: "net", signal: AbortSignal.timeout(5000),
      net: { bind: { localIp: host }, ...(peer ? {
        udpProbes: [{ port, payload, target: { kind: "unicast", host } }],
      } : { tcpCandidates: [{ host, port }] }) },
    }).getReader();
    try {
      const device = (await reader.read()).value;
      assert.equal(device.detail.port, port);
      assert.equal(device.detail.host, host);
      assert.ok(device.detail.bind.interfaceIndex);
      assert.deepEqual(device.toEndpoint(), protocol === "tcp" ?
        { transport: "net", protocol, host, port, bind: device.detail.bind } :
        { transport: "net", protocol, remoteHost: host, remotePort: port, bind: device.detail.bind });
      if (peer) assert.deepEqual(device.detail.rawProbeResponse, response);
    } finally { await reader.cancel(); }
  });
}
