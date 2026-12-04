import assert from "node:assert/strict";
import test from "node:test";
import { ALLBlue, createMiniAppALLBlue, DeviceUnavailableError, DisconnectedError, InvalidArgumentError,
  MiniAppTcpDriver, MiniAppUdpDriver, PacketTooBigError, TimeoutError, UnsupportedError } from "../build/index.mjs";
import { bytes, fixture, message, tick } from "./net-host.mjs";

const tcpEndpoint = { transport: "net", protocol: "tcp", host: "peer.test", port: 7341, bindWifi: true };
const udpEndpoint = { transport: "net", protocol: "udp", remoteHost: "peer.test", remotePort: 5681 };

test("MiniApp socket reports keep queued cancellations and UDP datagram boundaries", { timeout: 5000 }, async () => {
  const f = fixture();
  const miniapp = createMiniAppALLBlue({ api: f.api });
  await using tcp = await miniapp.open(tcpEndpoint);
  await using udp = await miniapp.open(udpEndpoint);
  const started = Promise.withResolvers(), release = Promise.withResolvers();
  f.tcp[0].write = buffer => {
    f.tcp[0].writes.push(new Uint8Array(buffer));
    started.resolve();
    return release.promise;
  };
  const old = tcp.writeReport(bytes(1, 2));
  await started.promise;
  const queued = tcp.writeReport(bytes(99));
  tcp.cancelWrites();
  assert.equal((await queued).unsubmittedBytes, 1);
  release.resolve();
  const report = await old;
  assert.equal(report.outcome, "cancelled");
  assert.equal(report.confirmedBytes, 2);
  assert.equal(report.observesSubmission, false);
  assert.equal((await tcp.writeReport(bytes(3))).outcome, "success");
  assert.deepEqual(f.tcp[0].writes, [bytes(1, 2), bytes(3)]);
  assert.equal((await udp.writeReport(bytes(4, 0, 5))).confirmedBytes, 3);
  assert.deepEqual(f.udp[0].sends.map(send => new Uint8Array(send.message)), [bytes(4, 0, 5)]);
});

test("wx TCP binds only its socket and tees partial stream reads and bounded writes", async t => {
  const { api, tcp } = fixture();
  globalThis.wx = api;
  globalThis.uni = {};
  t.after(() => { delete globalThis.wx; delete globalThis.uni; });
  const channel = await ALLBlue.open(tcpEndpoint);
  assert.ok(channel instanceof MiniAppTcpDriver);
  const [socket] = tcp;
  assert.deepEqual(socket.options, { address: tcpEndpoint.host, port: tcpEndpoint.port, bindWifi: true });
  const state = channel.watchState().getReader();
  assert.equal((await state.read()).value, "connected");
  const first = channel.watch().getReader(), second = channel.watch().getReader();
  const packets = channel.watchPackets().getReader();
  const pending = channel.readExact(4);
  socket.emit("Message", message(1, 2));
  await tick();
  socket.emit("Message", message(3, 4, 5));
  assert.deepEqual(await pending, bytes(1, 2, 3, 4));
  assert.deepEqual(await channel.tryRead(), bytes(5));
  (await first.read()).value.fill(0);
  assert.deepEqual((await second.read()).value, bytes(1, 2));
  assert.deepEqual((await packets.read()).value.data, bytes(1, 2));
  await channel.write(bytes(77, 3, 4, 88).subarray(1, 3));
  assert.deepEqual(socket.writes, [bytes(3, 4)]);
  const waiting = channel.readExact(1);
  socket.emit("Close");
  await assert.rejects(waiting, DisconnectedError);
  assert.equal((await state.read()).value, "disconnected");
  assert.equal((await state.read()).done, true);
  await assert.rejects(channel.write(bytes(9)), DisconnectedError);
  await channel.close();
  assert.equal(socket.listeners(), 0);
});

test("TCP open closes stalled, aborted and failed handshakes, preserving typed errors", async () => {
  const { api, tcp } = fixture();
  const create = api.createTCPSocket;
  api.createTCPSocket = () => Object.assign(create(), { connect() {} });
  const allblue = createMiniAppALLBlue({ api });
  await assert.rejects(allblue.open({ ...tcpEndpoint, connectTimeoutMs: 8 }), TimeoutError);
  const stop = new AbortController();
  const opening = allblue.open(tcpEndpoint, { signal: stop.signal });
  stop.abort();
  await assert.rejects(opening, { name: "AbortError" });
  const failed = allblue.open(tcpEndpoint);
  tcp.at(-1).emit("Error", { errMsg: "connection refused" });
  await assert.rejects(failed, DeviceUnavailableError);
  for (const socket of tcp) {
    assert.equal(socket.closes, 1);
    assert.equal(socket.listeners(), 0);
  }
  await assert.rejects(createMiniAppALLBlue({ api: {} }).open(tcpEndpoint), UnsupportedError);
});

test("uni UDP preserves datagrams, empty packets, local port, MTU, and JSCore stream fallback", async t => {
  const { api, udp } = fixture();
  globalThis.uni = api;
  const streams = [globalThis.ReadableStream, globalThis.WritableStream];
  globalThis.ReadableStream = globalThis.WritableStream = undefined;
  t.after(() => { delete globalThis.uni; [globalThis.ReadableStream, globalThis.WritableStream] = streams; });
  const channel = await ALLBlue.open({ ...udpEndpoint, localPort: 4734, broadcast: true, ringCapacity: 4 });
  assert.ok(channel instanceof MiniAppUdpDriver);
  assert.equal(channel.maxPacketSize, 1472);
  const [socket] = udp;
  assert.equal(socket.port, 4734);
  assert.equal(socket.broadcast, true);
  const packets = channel.watchPackets().getReader(), other = channel.watchPackets().getReader();
  const raw = channel.watch().getReader();
  socket.emit("Message", message(1, 2, 3));
  socket.emit("Message", message());
  socket.emit("Message", message(4, 5));
  for (const expected of [bytes(1, 2, 3), bytes(), bytes(4, 5)]) {
    (await other.read()).value.data.fill(0);
    assert.deepEqual((await packets.read()).value.data, expected);
    assert.deepEqual((await raw.read()).value, expected);
  }
  assert.deepEqual(await channel.readExact(3), bytes(2, 3, 4));
  await channel.clearReadBuffer();
  assert.deepEqual(await channel.tryRead(), bytes());
  const writer = channel.writable.getWriter();
  await writer.write(bytes(3, 4, 5).subarray(1));
  await channel.write(bytes());
  assert.deepEqual(socket.sends.map(s => [s.address, s.port, new Uint8Array(s.message)]),
    [[udpEndpoint.remoteHost, udpEndpoint.remotePort, bytes(4, 5)], [udpEndpoint.remoteHost, udpEndpoint.remotePort, bytes()]]);
  await assert.rejects(channel.write(new Uint8Array(1473)), PacketTooBigError);
  assert.equal(socket.sends.length, 2);
  await Promise.all([writer.close(), channel.close()]);
  assert.equal(socket.closes, 1);
  assert.equal(socket.listeners(), 0);
  const largest = await ALLBlue.open({ ...udpEndpoint, maxDatagramSize: 65507 });
  await largest.write(new Uint8Array(65507));
  await largest.close();
  await assert.rejects(ALLBlue.open({ ...udpEndpoint, maxDatagramSize: 65508 }), InvalidArgumentError);
});

test("injected Taro host serializes credit-limited TCP writes and never splits a UDP datagram", async () => {
  const { api, tcp, udp } = fixture();
  const allblue = createMiniAppALLBlue({ api });
  const flow = { initialCredits: 0, parsePacket: packet => ({ creditDelta: packet[0], newMtu: 2 }) };
  const channel = await allblue.open({ ...tcpEndpoint, customFlow: flow });
  const writing = channel.write(bytes(1, 2, 3));
  await tick();
  assert.equal(tcp[0].writes.length, 0);
  tcp[0].emit("Message", message(2));
  await writing;
  assert.deepEqual(tcp[0].writes, [bytes(1, 2), bytes(3)]);
  await channel.setCustomFlow(null);
  await channel.write(bytes(4, 5, 6));
  await assert.rejects(channel.write(bytes(1), { mode: "custom-flow" }), UnsupportedError);
  await channel.close();
  const datagram = await allblue.open(udpEndpoint);
  await datagram.setCustomFlow({ ...flow, initialCredits: 1, initialMtu: 2 });
  await assert.rejects(datagram.write(bytes(1, 2, 3)), PacketTooBigError);
  assert.deepEqual(udp[0].sends, []);
  await datagram.close();
});

test("promise-based socket connect settles once and maps native connection failures", async () => {
  const { api, tcp } = fixture();
  const create = api.createTCPSocket;
  api.createTCPSocket = () => Object.assign(create(), {
    connect() { this.emit("Connect"); return Promise.reject({ errno: 10060 }); },
  });
  const allblue = createMiniAppALLBlue({ api });
  await (await allblue.open(tcpEndpoint)).close();
  api.createTCPSocket = () => Object.assign(create(), { connect: () => Promise.reject({ errno: 10060 }) });
  await assert.rejects(allblue.open(tcpEndpoint), TimeoutError);
  assert.ok(tcp.every(socket => socket.closes === 1 && socket.listeners() === 0));
});

test("TCP metadata retains socket observations and omits unobserved values", async () => {
  const { api, tcp } = fixture();
  const channel = await createMiniAppALLBlue({ api }).open(tcpEndpoint);
  assert.deepEqual(await channel.netInfo(), {});
  const remoteInfo = { address: "192.168.4.22", port: 9100 };
  tcp[0].emit("Message", { ...message(), remoteInfo });
  assert.deepEqual(await channel.netInfo(), { remoteIp: remoteInfo.address, remotePort: 9100 });
  tcp[0].emit("Message", { ...message(), localInfo: { address: "192.168.4.7", port: 55000 } });
  await channel.close();
  assert.deepEqual(await channel.netInfo(), {
    localIp: "192.168.4.7", localPort: 55000, remoteIp: "192.168.4.22", remotePort: 9100,
  });
});

for (const protocol of ["tcp", "udp"]) {
  test("watch-only " + protocol + " drains successive host messages and bounds a paused subscriber", async t => {
    const f = fixture();
    const sdk = createMiniAppALLBlue({ api: f.api });
    const target = protocol === "tcp" ? tcpEndpoint : udpEndpoint;
    const ch = await sdk.open({ ...target, ringCapacity: 16 });
    t.after(() => ch.close());
    const socket = f[protocol][0];
    const fast = ch.watch({ queueCapacity: 1 }).getReader();
    const slow = ch.watch({ queueCapacity: 2 }).getReader();
    const packets = protocol === "udp" ? ch.watchPackets().getReader() : undefined;
    for (let frame = 0; frame < 128; frame++) {
      const data = Uint8Array.from({ length: frame % 2 ? 13 : 7 }, (_, i) => frame + i);
      socket.emit("Message", { message: data.buffer });
      assert.deepEqual((await fast.read()).value, data);
      if (packets) assert.deepEqual((await packets.read()).value.data, data);
    }
    assert.equal((await ch.tryRead(256)).length, 16);
    await ch.clearReadBuffer();
    assert.deepEqual((await slow.read()).value, Uint8Array.from({ length: 7 }, (_, i) => i));
    assert.deepEqual((await slow.read()).value, Uint8Array.from({ length: 13 }, (_, i) => 1 + i));
    socket.emit("Message", message(255));
    assert.deepEqual((await slow.read()).value, bytes(255));
    await fast.cancel();
    await slow.cancel();
    await packets?.cancel();
    await ch.close();
    assert.equal(socket.listeners(), 0);
  });
}

for (const protocol of ["tcp", "udp"]) {
  test(protocol + " publishes the first terminal cause and releases its lease once", async () => {
    for (const kind of ["networkLost", "transportError", "unknown", "localClose"]) {
      const host = fixture();
      const ch = await createMiniAppALLBlue({ api: host.api }).open(protocol === "tcp" ? tcpEndpoint : udpEndpoint);
      const [socket] = host[protocol];
      const states = ch.watchState().getReader();
      assert.equal((await states.read()).value, "connected");
      assert.equal(ch.disconnectReason, undefined);
      const pending = assert.rejects(ch.readExact(1));
      let calls = 0;
      ch.onTerminal(() => { calls++; assert.equal(ch.disconnectReason.kind, kind); });
      if (kind === "networkLost") ch.networkLost();
      if (kind === "transportError") socket.emit("Error", { errMsg: "socket failure" });
      if (kind === "unknown") socket.emit("Close");
      if (kind === "localClose") await ch.close();
      const next = await states.read();
      const last = next.value === "disconnecting" ? await states.read() : next;
      assert.equal(last.value, "disconnected");
      assert.equal(ch.state, "disconnected");
      assert.equal(ch.disconnectReason.kind, kind);
      if (kind === "transportError") assert.match(ch.disconnectReason.message, /socket failure/);
      const first = ch.disconnectReason;
      ch.networkLost();
      await ch.close();
      socket.emit("Close");
      assert.equal(ch.disconnectReason, first);
      assert.equal((await states.read()).done, true);
      ch.onTerminal(() => calls++);
      assert.equal(calls, 2);
      await pending;
    }
  });
}
