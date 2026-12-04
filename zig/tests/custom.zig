const std = @import("std");
const sdk = @import("allblue");
const t = std.testing;

const Driver = struct {
    sink: ?*sdk.CustomSink = null,
    closes: usize = 0,
    detaches: usize = 0,
    fail_attach: bool = false,
    fail_write: bool = false,
    entered: ?*std.Thread.ResetEvent = null,

    fn from(ctx: *anyopaque) *Driver {
        return @ptrCast(@alignCast(ctx));
    }

    fn attach(ctx: *anyopaque, sink: *sdk.CustomSink) sdk.Error!void {
        const d = from(ctx);
        d.sink = sink;
        if (d.fail_attach) return error.Busy;
    }
    fn detach(ctx: *anyopaque, sink: *sdk.CustomSink) void {
        const d = from(ctx);
        std.debug.assert(d.sink == sink);
        d.sink = null;
        d.detaches += 1;
    }
    fn write(ctx: *anyopaque, bytes: []const u8, op: sdk.CustomWriteContext) sdk.DriverWriteResult {
        const d = from(ctx);
        if (op.isCancelled()) return .{ .confirmed_bytes = 0, .failure = error.Cancelled };
        if (d.entered) |event| {
            event.set();
            var timer = std.time.Timer.start() catch unreachable;
            while (!op.isCancelled() and timer.read() < 3 * std.time.ns_per_s) std.Thread.yield() catch {};
            return .{ .confirmed_bytes = 0, .failure = if (op.isCancelled()) error.Cancelled else error.Timeout };
        }
        op.submitted();
        if (d.fail_write and bytes[0] == 4) return .{ .confirmed_bytes = 1, .failure = error.Io, .delivery_unknown = true };
        d.sink.?.pushData(bytes);
        return .{ .confirmed_bytes = bytes.len };
    }
    fn maxPacket(_: *anyopaque) usize {
        return 3;
    }
    fn close(ctx: *anyopaque) sdk.Error!void {
        from(ctx).closes += 1;
    }
    fn endpoint(self: *Driver) sdk.CustomEndpoint {
        return .{ .driver = .{
            .context = self,
            .attach = attach,
            .detach = detach,
            .close = close,
            .write_packet = write,
            .max_packet_size = maxPacket,
            .observes_submission = true,
            .confirmation = .peer_acknowledged,
        } };
    }
};

test "public custom endpoint keeps an externally owned stream and ignores stale callbacks" {
    for ([_]sdk.DriverOwnership{ .borrowed, .transferred }) |ownership| {
        var driver = Driver{};
        var ep = driver.endpoint();
        ep.ownership = ownership;
        var ch = try sdk.open(.{ .custom = ep });
        defer ch.close();
        const first = driver.sink.?.retain();
        defer first.release();
        const report = try ch.writeReport(&.{ 1, 2, 3, 4 }, .{});
        try t.expectEqual(sdk.WriteOutcome.success, report.outcome);
        try t.expectEqual(sdk.WriteConfirmation.peer_acknowledged, report.confirmation);
        var buffer: [4]u8 = undefined;
        try ch.readExact(&buffer, 1000);
        try t.expectEqualSlices(u8, &.{ 1, 2, 3, 4 }, &buffer);
        try first.disconnect(.network_lost);
        ch.close();
        ch.close();
        try t.expectEqual(sdk.DisconnectKind.network_lost, (try ch.disconnectReason()).?.kind);
        try t.expectEqual(@as(usize, 1), driver.detaches);
        try t.expectEqual(@as(usize, @intFromBool(ownership == .transferred)), driver.closes);
        var next = try sdk.open(.{ .custom = driver.endpoint() });
        defer next.close();
        first.pushData(&.{9});
        first.notifyWriteReady();
        try first.disconnect(.unknown);
        try t.expectEqual(@as(usize, 0), try next.tryRead(&buffer));
        try t.expect((try next.disconnectReason()) == null);
    }
}

test "partial custom attach cleans up exactly once" {
    for ([_]sdk.DriverOwnership{ .borrowed, .transferred }) |ownership| {
        var driver = Driver{ .fail_attach = true };
        var ep = driver.endpoint();
        ep.ownership = ownership;
        try t.expectError(error.Busy, sdk.open(.{ .custom = ep }));
        try t.expect(driver.sink == null);
        try t.expectEqual(@as(usize, 1), driver.detaches);
        try t.expectEqual(@as(usize, @intFromBool(ownership == .transferred)), driver.closes);
    }
}

test "custom datagrams stay whole and stream writes report a partial packet" {
    var driver = Driver{};
    var datagram = driver.endpoint();
    datagram.driver.framing = .datagram;
    var udp = try sdk.open(.{ .custom = datagram });
    defer udp.close();
    const oversized = try udp.writeReport("1234", .{});
    try t.expectEqual(error.PacketTooBig, oversized.failure.?);
    try t.expectEqual(@as(usize, 4), oversized.unsubmitted_bytes);
    udp.close();
    driver.fail_write = true;
    var stream = try sdk.open(.{ .custom = driver.endpoint() });
    defer stream.close();
    const report = try stream.writeReport(&.{ 1, 2, 3, 4, 5, 6, 7 }, .{});
    try t.expectEqual(error.Io, report.failure.?);
    try t.expectEqual(@as(usize, 4), report.confirmed_bytes);
    try t.expectEqual(@as(?usize, 2), report.submitted_unknown_bytes);
    try t.expectEqual(@as(usize, 1), report.unsubmitted_bytes);
}

test "custom callback observes channel cancellation and following write succeeds" {
    var entered = std.Thread.ResetEvent{};
    var d = Driver{ .entered = &entered };
    var ch = try sdk.open(.{ .custom = d.endpoint() });
    defer ch.close();
    const Task = struct {
        ch: *sdk.Channel,
        result: sdk.Error!sdk.WriteReport = undefined,
        fn run(self: *@This()) void {
            self.result = self.ch.writeReport("abc", .{});
        }
    };
    var work = Task{ .ch = &ch };
    const thread = try std.Thread.spawn(.{}, Task.run, .{&work});
    {
        defer thread.join();
        defer ch.cancelWrites() catch unreachable;
        try entered.timedWait(3 * std.time.ns_per_s);
    }
    try t.expectEqual(sdk.WriteOutcome.cancelled, (try work.result).outcome);
    d.entered = null;
    try t.expectEqual(sdk.WriteOutcome.success, (try ch.writeReport("x", .{})).outcome);
}
