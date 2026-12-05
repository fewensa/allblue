import assert from "node:assert/strict";
import test from "node:test";
import { ALLBlue, createMiniAppALLBlue, IoError, PermissionDeniedError, UnsupportedError } from "../build/index.mjs";
import { bytes, fixture, message, tick } from "./net-host.mjs";

const probe = { target: "device-subnet.test", port: 24567, responsePort: 27345,
  payload: bytes(0, 9, 8, 7, 0).subarray(1, 4) };
const net = { udpProbes: [probe, { ...probe, port: 24568 }] };
test("Taro discovery shares the response port, sends caller bytes, deduplicates peers, and stops on cancel", async t => {
  const { api, udp } = fixture();
  globalThis.Taro = api;
  t.after(() => delete globalThis.Taro);
  const reader = ALLBlue.discover({ transport: "net", net }).getReader();
  assert.equal(udp.length, 1);
  const [socket] = udp;
  assert.equal(socket.port, probe.responsePort);
  assert.equal(socket.broadcast, true);
  assert.deepEqual(socket.sends.map(s => [s.address, s.port, new Uint8Array(s.message)]),
    net.udpProbes.map(p => [p.target, p.port, bytes(9, 8, 7)]));
  const remoteInfo = { address: "responder.test", port: 35123 };
  const event = { ...message(6, 5, 4), remoteInfo };
  socket.emit("Message", event);
  socket.emit("Message", event);
  socket.emit("Message", { ...message(9), remoteInfo: { ...remoteInfo, port: 35124 } });
  new Uint8Array(event.message).fill(0);
  const device = (await reader.read()).value;
  assert.deepEqual(device.detail, { kind: "net", host: remoteInfo.address, port: remoteInfo.port,
    protocol: "udp", rawProbeResponse: bytes(6, 5, 4) });
  assert.equal(device.transport, "net");
  assert.deepEqual(device.toEndpoint(), { transport: "net", protocol: "udp",
    remoteHost: remoteInfo.address, remotePort: remoteInfo.port });
  assert.equal((await reader.read()).value.detail.port, 35124);
  await reader.cancel();
  assert.equal(socket.closes, 1);
  assert.equal(socket.listeners(), 0);
});
test("abort releases probe receivers and pending candidate connections", async () => {
  const { api, tcp, udp } = fixture();
  const create = api.createTCPSocket;
  api.createTCPSocket = () => Object.assign(create(), { connect() {} });
  const stop = new AbortController();
  const reader = createMiniAppALLBlue({ api }).discover({ transport: "net", signal: stop.signal, net: {
    udpProbes: [{ ...probe, intervalMs: 20 }], tcpCandidates: [{ host: "pending.test", port: 27772 }],
  } }).getReader();
  const pending = reader.read();
  stop.abort();
  assert.equal((await pending).done, true);
  await tick();
  for (const socket of [...tcp, ...udp]) {
    assert.equal(socket.closes, 1);
    assert.equal(socket.listeners(), 0);
  }
});
test("TCP-only discovery visits only supplied candidates and ends after the final handshake", async () => {
  const { api, tcp, udp } = fixture();
  const candidate = { host: "candidate.test", port: 24321, bindWifi: true };
  const reader = createMiniAppALLBlue({ api }).discover({ transport: "net",
    net: { tcpCandidates: [candidate, candidate] } }).getReader();
  const device = (await reader.read()).value;
  assert.equal(device.detail.protocol, "tcp");
  assert.deepEqual(device.toEndpoint(), { transport: "net", protocol: "tcp", host: candidate.host, port: candidate.port, bindWifi: true });
  assert.equal((await reader.read()).done, true);
  assert.equal(udp.length, 0);
  assert.ok(tcp.every(socket => socket.closes === 1));
});
test("discovery reports missing capabilities and host errors and releases earlier sockets", async () => {
  const { api, udp } = fixture();
  const discover = (api, net) => createMiniAppALLBlue({ api }).discover({ transport: "net", net }).getReader();
  await assert.rejects(discover({}, net).read(), UnsupportedError);
  const reader = discover(api, net);
  udp[0].emit("Error", { errMsg: "permission denied" });
  await assert.rejects(reader.read(), PermissionDeniedError);
  assert.equal(udp[0].closes, 1);
  api.createUDPSocket = () => { throw new Error("socket failure"); };
  await assert.rejects(discover(api, net).read(), IoError);
  await assert.rejects(discover({}, {}).read(), UnsupportedError);
  assert.equal((await discover(api, {}).read()).done, true);
});

test("the first accepted UDP reply stops only UDP, even with a retained reader", async () => {
  const { api, udp, tcp } = fixture();
  const create = api.createTCPSocket;
  api.createTCPSocket = () => Object.assign(create(), { connect() {} });
  const blue = createMiniAppALLBlue({ api });
  const reader = blue.discover({ transport: "net",
    filter: device => device.detail.protocol === "tcp" || device.detail.rawProbeResponse[0] === 42,
    net: { stopUdpOnFirstMatch: true, udpProbes: [
      { ...probe, target: { kind: "directedBroadcast", cidr: "192.168.4.10/27" } },
      { ...probe, startAfterMs: 40, target: { kind: "hostSweep", cidr: "192.168.5.0/28", maxHosts: 14 } },
    ], tcpCandidates: [{ host: "fixture.test", port: 24567 }] },
  }).getReader();
  const socket = udp[0];
  assert.deepEqual(socket.sends.map(s => s.address), ["192.168.4.31"]);
  const remoteInfo = { address: "192.168.4.10", port: probe.port };
  socket.emit("Message", { ...message(1), remoteInfo });
  assert.equal(socket.closes, 0);
  socket.emit("Message", { ...message(42), remoteInfo });
  assert.equal((await reader.read()).value.detail.rawProbeResponse[0], 42);
  assert.equal(socket.closes, 1);
  assert.equal(blue.isDiscovering("net"), true);
  tcp[0].emit("Connect");
  assert.equal((await reader.read()).value.detail.protocol, "tcp");
  await new Promise(resolve => setTimeout(resolve, 65));
  assert.equal(blue.isDiscovering("net"), false);
  assert.equal(udp.length, 1);
  assert.equal(socket.sends.length, 1);
  await reader.cancel();
  assert.equal(socket.closes, 1);
});

test("host sweeps respect explicit host and rate limits", async () => {
  const { api, udp } = fixture();
  const blue = createMiniAppALLBlue({ api });
  const scan = maxHosts => blue.discover({ transport: "net", net: { udpProbes: [
    { ...probe, target: { kind: "hostSweep", cidr: "192.168.6.1/24", maxHosts }, intervalMs: 25 },
  ] } }).getReader();
  await assert.rejects(scan(255).read(), { name: "InvalidArgumentError" });
  const reader = scan(2);
  assert.deepEqual(udp[0].sends.map(s => s.address), ["192.168.6.1"]);
  await new Promise(resolve => setTimeout(resolve, 100));
  assert.deepEqual(udp[0].sends.map(s => s.address), ["192.168.6.1", "192.168.6.2"]);
  await reader.cancel();
});

test("interfaces expose only observed local address and prefix", async () => {
  const query = fields => createMiniAppALLBlue({ api: { getLocalIPAddress: ({ success }) => success(fields) } }).net.interfaces();
  assert.deepEqual(await query({ localip: "192.168.4.7", netmask: "255.255.255.224" }), [{ localIp: "192.168.4.7", prefixLen: 27 }]);
  assert.deepEqual(await query({ localip: "192.168.4.7" }), [{ localIp: "192.168.4.7" }]);
  await assert.rejects(query({ localip: "192.168.4.7", netmask: "255.0.255.0" }), { name: "InvalidArgumentError" });
  await assert.rejects(createMiniAppALLBlue({ api: {} }).net.interfaces(), UnsupportedError);
});

test("cancel before delayed start allocates no socket, and unsupported binding sends nothing", async () => {
  const { api, udp } = fixture();
  const blue = createMiniAppALLBlue({ api });
  const reader = blue.discover({ transport: "net", net: { udpProbes: [{ ...probe, startAfterMs: 10 }] } }).getReader();
  await reader.cancel();
  await new Promise(resolve => setTimeout(resolve, 25));
  assert.equal(udp.length, 0);
  const bound = blue.discover({ transport: "net", net: { ...net, bind: { interfaceIndex: 2 } } }).getReader();
  await assert.rejects(bound.read(), UnsupportedError);
  assert.equal(udp.length, 0);
});

test("net-only host skips BLE during aggregate discovery", async () => {
  const sdk = createMiniAppALLBlue({ api: { createTCPSocket() { assert.fail("unexpected socket"); } } });
  assert.deepEqual(sdk.supportedTransports(), new Set(["net"]));
  assert.equal(sdk.supportsTransport("all"), true);
  assert.deepEqual(await sdk.devices(), []);
  assert.equal((await sdk.discover().getReader().read()).done, true);
});
