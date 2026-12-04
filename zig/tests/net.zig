const std = @import("std");
const sdk = @import("allblue");
const posix = std.posix;
const t = std.testing;
const host = "127.0.0.1";
const query = "q\x00?";
const reply = "r\x00!";

fn readable(fd: posix.socket_t) !void {
    var fds = [_]posix.pollfd{.{ .fd = fd, .events = posix.POLL.IN, .revents = 0 }};
    if (try posix.poll(&fds, 4000) == 0) return error.Timeout;
}

const Peer = struct {
    socket: std.net.Stream,
    port: u16,

    fn init(udp: bool) !Peer {
        const fd = try posix.socket(posix.AF.INET, if (udp) posix.SOCK.DGRAM else posix.SOCK.STREAM, 0);
        const socket = std.net.Stream{ .handle = fd };
        errdefer socket.close();
        var addr = try std.net.Address.parseIp4(host, 0);
        try posix.bind(fd, &addr.any, addr.getOsSockLen());
        if (!udp) try posix.listen(fd, 1);
        var len = addr.getOsSockLen();
        try posix.getsockname(fd, &addr.any, &len);
        return .{ .socket = socket, .port = addr.getPort() };
    }

    fn replyUdp(self: Peer) !void {
        const fd = self.socket.handle;
        try readable(fd);
        var src: std.net.Address = undefined;
        var len: posix.socklen_t = @sizeOf(std.net.Address);
        var buf: [32]u8 = undefined;
        const n = try posix.recvfrom(fd, &buf, 0, &src.any, &len);
        try t.expectEqualSlices(u8, query, buf[0..n]);
        try t.expectEqual(reply.len, try posix.sendto(fd, reply, 0, &src.any, len));
    }
};

test "TCP channel exchanges a byte stream on an ephemeral port" {
    const peer = try Peer.init(false);
    defer peer.socket.close();
    var ch = try sdk.open(.{ .tcp = .{ .host = host, .port = peer.port, .bind = .{ .local_ip = host } } });
    defer ch.close();
    try readable(peer.socket.handle);
    const conn = std.net.Stream{ .handle = try posix.accept(peer.socket.handle, null, null, 0) };
    defer conn.close();
    try ch.write(query, .default);
    var buf: [query.len]u8 = undefined;
    var n: usize = 0;
    while (n < buf.len) {
        try readable(conn.handle);
        const read = try conn.read(buf[n..]);
        if (read == 0) return error.EndOfStream;
        n += read;
    }
    try t.expectEqualSlices(u8, query, &buf);
    try conn.writeAll(reply);
    try ch.readExact(&buf, 4000);
    try t.expectEqualSlices(u8, reply, &buf);
}

test "UDP channel exchanges datagrams on an ephemeral port" {
    const peer = try Peer.init(true);
    defer peer.socket.close();
    var ch = try sdk.open(.{ .udp = .{ .remote_host = host, .remote_port = peer.port, .max_datagram_size = 100 } });
    defer ch.close();
    try t.expectEqual(@as(usize, 100), ch.maxPacketSize());
    const Receiver = struct {
        done: std.Thread.ResetEvent = .{},
        port: u16,
        matches: bool = false,
        fn receive(self: *@This(), packet: sdk.Packet) void {
            self.matches = packet.kind == .data and packet.remote_port == self.port and
                std.mem.eql(u8, packet.remote_ip orelse "", host) and packet.source != null;
            self.done.set();
        }
    };
    var receiver: Receiver = .{ .port = peer.port };
    var sub = try ch.watchPackets(&receiver, Receiver.receive);
    defer sub.cancel();
    try ch.write(query, .single_packet);
    try peer.replyUdp();
    try receiver.done.timedWait(4 * std.time.ns_per_s);
    try t.expect(receiver.matches);
    var buf: [reply.len]u8 = undefined;
    try ch.readExact(&buf, 4000);
    try t.expectEqualSlices(u8, reply, &buf);
}

const Result = struct {
    ready: std.Thread.ResetEvent = .{},
    device: std.mem.Allocator.Error!sdk.ALLBlueDevice = undefined,

    fn found(self: *Result, device: sdk.ALLBlueDevice) void {
        self.device = device.clone(t.allocator);
        self.ready.set();
    }
};

fn discover(udp: bool) !void {
    const peer = try Peer.init(udp);
    defer peer.socket.close();
    var result = Result{};
    {
        const options: sdk.NetDiscoveryOptions = .{
            .bind = .{ .local_ip = host },
            .udp_probes = if (udp) &.{.{ .target = .{ .unicast = host }, .port = peer.port, .payload = query }} else &.{},
            .tcp_candidates = if (udp) &.{} else &.{.{ .host = host, .port = peer.port }},
        };
        var scan = try sdk.discoverNet(t.allocator, options, &result, Result.found);
        defer scan.cancel();
        if (udp) try peer.replyUdp();
        try result.ready.timedWait(4 * std.time.ns_per_s);
    }
    const dev = try result.device;
    defer dev.deinit(t.allocator);
    try t.expectEqual(sdk.Transport.net, dev.transport);
    try t.expectEqualStrings(host, dev.detail.net.host);
    const ep = dev.toEndpoint();
    if (udp) {
        try t.expectEqualSlices(u8, reply, dev.detail.net.raw_probe_response);
        try t.expectEqual(peer.port, ep.udp.remote_port);
    } else {
        try t.expectEqual(peer.port, ep.tcp.port);
    }
}

test "unicast UDP probe discovery retains the binary response" {
    try discover(true);
}
test "TCP candidate discovery retains the reachable endpoint" {
    try discover(false);
}

test "UDP local close retains its cause through repeated cleanup" {
    const peer = try Peer.init(true);
    defer peer.socket.close();
    var ch = try sdk.open(.{ .udp = .{ .remote_host = host, .remote_port = peer.port } });
    defer ch.close();
    try t.expect((try ch.disconnectReason()) == null);
    ch.close();
    ch.close();
    try t.expectEqual(sdk.DisconnectKind.local_close, (try ch.disconnectReason()).?.kind);
}
