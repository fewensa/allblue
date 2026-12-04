const std = @import("std");
const sdk = @import("allblue");
const posix = std.posix;
const t = std.testing;
const host = "127.0.0.1";
const query = "q\x00?";
const reply = "r\x00!";

test "desktop host reports unsupported process routing" {
    if (@import("builtin").target.abi == .android) return error.SkipZigTest;
    try t.expectError(error.Unsupported, sdk.ProcessNetworkBinding.acquire(.{ .network_handle = 42 }));
    try t.expectError(error.Unsupported, sdk.ProcessNetworkBinding.acquireWifi(.{ .ssid = .{ .exact = "Station" } }, true));
}

fn readable(fd: posix.socket_t) !void {
    var fds = [_]posix.pollfd{.{ .fd = fd, .events = posix.POLL.IN, .revents = 0 }};
    if (try posix.poll(&fds, 4000) == 0) return error.Timeout;
}

const Peer = struct {
    socket: std.net.Stream,
    port: u16,

    fn init(udp: bool) !Peer {
        return bind(udp, true);
    }

    fn bind(udp: bool, listening: bool) !Peer {
        const fd = try posix.socket(posix.AF.INET, if (udp) posix.SOCK.DGRAM else posix.SOCK.STREAM, 0);
        const socket = std.net.Stream{ .handle = fd };
        errdefer socket.close();
        var addr = try std.net.Address.parseIp4(host, 0);
        try posix.bind(fd, &addr.any, addr.getOsSockLen());
        if (!udp and listening) try posix.listen(fd, 1);
        var len = addr.getOsSockLen();
        try posix.getsockname(fd, &addr.any, &len);
        return .{ .socket = socket, .port = addr.getPort() };
    }

    fn replyUdp(self: Peer) !void {
        try self.replyUdpWith(reply);
    }

    fn replyUdpWith(self: Peer, payload: []const u8) !void {
        const fd = self.socket.handle;
        try readable(fd);
        var src: std.net.Address = undefined;
        var len: posix.socklen_t = @sizeOf(std.net.Address);
        var buf: [32]u8 = undefined;
        const n = try posix.recvfrom(fd, &buf, 0, &src.any, &len);
        try t.expectEqualSlices(u8, query, buf[0..n]);
        try t.expectEqual(payload.len, try posix.sendto(fd, payload, 0, &src.any, len));
    }
};

test "bound discovery stops after an accepted reply" {
    const rows = try sdk.interfaces(t.allocator);
    defer sdk.freeInterfaces(t.allocator, rows);
    const bind = for (rows) |row| {
        if (row.bind.local_ip) |ip| {
            if (std.mem.eql(u8, ip, host)) {
                try t.expectEqual(sdk.NetInterfaceKind.loopback, row.kind);
                try t.expect(row.prefix_len <= 32);
                break row.bind;
            }
        }
    } else return error.MissingLoopback;
    const first = try Peer.init(true);
    defer first.socket.close();
    const second = try Peer.init(true);
    defer second.socket.close();
    const delayed = try Peer.init(true);
    defer delayed.socket.close();
    const Context = struct {
        ended: std.Thread.ResetEvent = .{},
        status: ?sdk.Error = null,
        port: u16 = 0,
        fn filter(_: *@This(), device: sdk.Device) bool {
            return std.mem.eql(u8, device.detail.net.raw_probe_response, reply);
        }
        fn found(self: *@This(), device: sdk.Device) void {
            self.port = device.detail.net.port;
        }
        fn finished(self: *@This(), status: ?sdk.Error, _: []const u8) void {
            self.status = status;
            self.ended.set();
        }
    };
    var context = Context{};
    const target: sdk.UdpProbeTarget = .{ .host_sweep = .{ .cidr = host ++ "/32", .max_hosts = 1 } };
    var scan = try sdk.discoverNetWithObserver(t.allocator, .{
        .bind = bind,
        .stop_udp_on_first_match = true,
        .interactive = true,
        .udp_probes = &.{
            .{ .target = target, .port = first.port, .payload = query, .interval_ms = 100 },
            .{ .target = target, .port = second.port, .payload = query, .interval_ms = 100, .start_after_ms = 100 },
            .{ .target = target, .port = delayed.port, .payload = query, .interval_ms = 100, .start_after_ms = 800 },
        },
    }, &context, .{ .filter = Context.filter, .on_device = Context.found, .on_finished = Context.finished });
    defer scan.cancel();
    try first.replyUdpWith("wrong");
    try second.replyUdp();
    try context.ended.timedWait(3 * std.time.ns_per_s);
    try t.expectEqual(@as(?sdk.Error, null), context.status);
    try t.expectEqual(second.port, context.port);
    var fds = [_]posix.pollfd{.{ .fd = delayed.socket.handle, .events = posix.POLL.IN, .revents = 0 }};
    try t.expectEqual(@as(usize, 0), try posix.poll(&fds, 850));
}

test "shared hotspot TCP and UDP" {
    const tcp_port = std.posix.getenv("ALLBLUE_HOTSPOT_TCP_PORT") orelse return error.SkipZigTest;
    const udp_port = std.posix.getenv("ALLBLUE_HOTSPOT_UDP_PORT") orelse return error.SkipZigTest;
    const wifi = sdk.WifiHotspotConfig{ .ssid = .{ .exact = "Printer" } };
    var tcp = try sdk.open(.{ .tcp = .{ .host = host, .port = try std.fmt.parseInt(u16, tcp_port, 10),
        .wifi = wifi, .open_options = .{ .interactive = true } } });
    defer tcp.close();
    var udp = try sdk.open(.{ .udp = .{ .remote_host = host, .remote_port = try std.fmt.parseInt(u16, udp_port, 10),
        .wifi = wifi } });
    defer udp.close();
    try tcp.write("T", .default);
    tcp.close();
    try udp.write("U", .default);
}

test "TCP and UDP reject competing hotspot and explicit routes" {
    const wifi = sdk.WifiHotspotConfig{ .ssid = .{ .exact = "Printer" } };
    const bind = sdk.NetworkBinding{ .local_ip = host };
    for ([_]sdk.Endpoint{
        .{ .tcp = .{ .host = host, .port = 9100, .bind = bind, .wifi = wifi } },
        .{ .udp = .{ .remote_host = host, .remote_port = 9101, .bind = bind, .wifi = wifi } },
    }) |endpoint| try t.expectError(error.InvalidArg, sdk.open(endpoint));
}

test "TCP retry stays within one timeout and wakes on cancellation" {
    const peer = try Peer.bind(false, false);
    defer peer.socket.close();
    var ep: sdk.TcpEndpoint = .{ .host = host, .port = peer.port, .open_options = .{
        .retry = .{ .max_attempts = 4, .delay_ms = 3000, .timeout_ms = 100 },
    } };
    try t.expectError(error.Timeout, sdk.ALLBlue.open(.{ .tcp = ep }));

    const control = try sdk.OpenControl.init(.{ .max_attempts = 4, .delay_ms = 3000, .timeout_ms = 6000 });
    defer control.deinit();
    const cancel = struct {
        fn afterDelay(token: sdk.OpenControl) void {
            std.Thread.sleep(100 * std.time.ns_per_ms);
            token.cancel();
        }
    };
    ep.open_options = .{ .control = control };
    const thread = try std.Thread.spawn(.{}, cancel.afterDelay, .{control});
    defer thread.join();
    var elapsed = try std.time.Timer.start();
    try t.expectError(error.Cancelled, sdk.ALLBlue.open(.{ .tcp = ep }));
    try t.expect(elapsed.read() < 2 * std.time.ns_per_s);
}

test "TCP channel exchanges a byte stream on an ephemeral port" {
    const peer = try Peer.init(false);
    defer peer.socket.close();
    var ch = try sdk.open(.{ .tcp = .{ .host = host, .port = peer.port, .bind = .{ .local_ip = host } } });
    defer ch.close();
    try readable(peer.socket.handle);
    var addr: std.net.Address = undefined;
    var len: posix.socklen_t = @sizeOf(std.net.Address);
    const conn = std.net.Stream{ .handle = try posix.accept(peer.socket.handle, &addr.any, &len, 0) };
    defer conn.close();
    const info = try ch.netInfo();
    try t.expect(info.local.?.eql(addr));
    try t.expect(info.remote.?.eql(try std.net.Address.parseIp4(host, peer.port)));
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

test "UDP reports OS acceptance and never submits an oversized datagram" {
    const peer = try Peer.init(true);
    defer peer.socket.close();
    var ch = try sdk.open(.{ .udp = .{ .remote_host = host, .remote_port = peer.port, .max_datagram_size = 4 } });
    defer ch.close();
    const Observer = struct {
        fn submitted(ctx: ?*anyopaque) void {
            const n: *usize = @ptrCast(@alignCast(ctx));
            n.* += 1;
        }
    };
    var calls: usize = 0;
    const opts = sdk.WriteReportOptions{ .on_submitted = Observer.submitted, .context = &calls };
    const failed = try ch.writeReport("12345", opts);
    try t.expectEqual(sdk.WriteOutcome.failure, failed.outcome);
    try t.expectEqual(error.PacketTooBig, failed.failure.?);
    try t.expectEqual(@as(usize, 5), failed.unsubmitted_bytes);
    try t.expectEqual(@as(usize, 0), calls);
    try ch.cancelWrites();
    const report = try ch.writeReport(query, opts);
    try t.expectEqual(sdk.WriteOutcome.success, report.outcome);
    try t.expectEqual(sdk.WriteConfirmation.os_accepted, report.confirmation);
    try t.expect(report.observes_submission);
    try t.expectEqual(query.len, report.confirmed_bytes);
    try t.expectEqual(@as(?usize, 0), report.submitted_unknown_bytes);
    try t.expectEqual(@as(usize, 0), report.unsubmitted_bytes);
    try t.expectEqual(@as(usize, 1), calls);
    try peer.replyUdp();
}

test "cancel active TCP write retains the kernel accepted prefix" {
    const peer = try Peer.init(false);
    defer peer.socket.close();
    const buffer_size: c_int = 4096;
    try posix.setsockopt(peer.socket.handle, posix.SOL.SOCKET, posix.SO.RCVBUF, std.mem.asBytes(&buffer_size));
    var channel = try sdk.open(.{ .tcp = .{ .host = host, .port = peer.port, .send_buffer_size = 4096 } });
    defer channel.close();
    const conn = std.net.Stream{ .handle = try posix.accept(peer.socket.handle, null, null, 0) };
    defer conn.close();
    const Write = struct {
        channel: *sdk.Channel,
        payload: []const u8,
        result: sdk.Error!sdk.WriteReport = undefined,

        fn run(self: *@This()) void {
            self.result = self.channel.writeReport(self.payload, .{});
        }
    };
    const payload = try t.allocator.alloc(u8, 4 * 1024 * 1024);
    defer t.allocator.free(payload);
    @memset(payload, 42);
    var write = Write{ .channel = &channel, .payload = payload };
    const thread = try std.Thread.spawn(.{}, Write.run, .{&write});
    {
        defer thread.join();
        defer channel.cancelWrites() catch unreachable;
        try readable(conn.handle);
    }
    const report = try write.result;
    try t.expectEqual(sdk.WriteOutcome.cancelled, report.outcome);
    try t.expectEqual(error.Cancelled, report.failure.?);
    try t.expect(report.confirmed_bytes > 0 and report.confirmed_bytes < payload.len);
    try t.expectEqual(payload.len - report.confirmed_bytes, report.unsubmitted_bytes);
    try t.expectEqual(@as(?usize, 0), report.submitted_unknown_bytes);
    var remaining = report.confirmed_bytes;
    var buffer: [4096]u8 = undefined;
    while (remaining > 0) {
        try readable(conn.handle);
        const n = try conn.read(buffer[0..@min(remaining, buffer.len)]);
        try t.expect(n > 0 and std.mem.allEqual(u8, buffer[0..n], 42));
        remaining -= n;
    }
    try t.expectEqual(sdk.WriteOutcome.success, (try channel.writeReport("X", .{})).outcome);
    try readable(conn.handle);
    try t.expectEqual(@as(usize, 1), try conn.read(buffer[0..1]));
    try t.expectEqual(@as(u8, 'X'), buffer[0]);
}
