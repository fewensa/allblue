const std = @import("std");
const sdk = @import("allblue");
const t = std.testing;

const Driver = struct {
    sink: ?*sdk.CustomSink = null,
    closes: usize = 0,
    detaches: usize = 0,
    fail_attach: bool = false,
    attach_delay_ns: u64 = 0,
    cancel_on_attach: ?sdk.OpenControl = null,
    fail_write: bool = false,
    reads: usize = 0,
    payload: std.atomic.Value(u32) = .init(20),
    entered: ?*std.Thread.ResetEvent = null,

    fn from(ctx: *anyopaque) *Driver {
        return @ptrCast(@alignCast(ctx));
    }

    fn attach(ctx: *anyopaque, sink: *sdk.CustomSink) sdk.Error!void {
        const d = from(ctx);
        d.sink = sink;
        if (d.attach_delay_ns != 0) std.Thread.sleep(d.attach_delay_ns);
        if (d.cancel_on_attach) |control| control.cancel();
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
        try t.expect(ch.asBle() == null);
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
    const Receiver = struct {
        frames: [2][3]u8 = undefined,
        count: usize = 0,
        fn receive(self: *@This(), packet: sdk.Packet) void {
            if (self.count < self.frames.len and packet.data.len == 3)
                @memcpy(&self.frames[self.count], packet.data);
            self.count += 1;
        }
    };
    var receiver = Receiver{ .frames = .{ .{ 0, 0, 0 }, .{ 0, 0, 0 } } };
    var subscription = try udp.watchPackets(&receiver, Receiver.receive);
    defer subscription.cancel();
    driver.sink.?.pushData("one");
    driver.sink.?.pushData("two");
    subscription.cancel();
    try t.expectEqual(@as(usize, 2), receiver.count);
    try t.expectEqualStrings("one", &receiver.frames[0]);
    try t.expectEqualStrings("two", &receiver.frames[1]);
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

const Gatt = struct {
    fn profile(_: *anyopaque) sdk.Error!sdk.BleProfileInfo {
        return .{ .service_uuid = try .init("ff00"), .write_uuid = try .init("ff02"), .notify_uuid = null, .flow_uuid = try sdk.BleProfileUuid.init("ff03"), .write_with_response = false, .write_mode = .ivt_ff03 };
    }
    fn read(ctx: *anyopaque, characteristic: [:0]const u8, service: ?[:0]const u8, timeout: u32, bytes: []u8) sdk.Error!usize {
        if (service) |id| if (!std.mem.startsWith(u8, id, "0000ff00-")) return error.NotFound;
        if (!std.mem.startsWith(u8, characteristic, "0000ff01-")) return error.NotFound;
        if (timeout != 250) return error.Timeout;
        Driver.from(ctx).reads += 1;
        @memset(bytes, 0xAB);
        return bytes.len;
    }
    fn mtu(ctx: *anyopaque, peer: ?u32) sdk.Error!sdk.BleMtu {
        const payload = Driver.from(ctx).payload.load(.acquire);
        return .{ .att_mtu = null, .max_write_payload = payload, .peer_limit = peer, .effective_payload = payload };
    }
};

test "only custom GATT drivers advertise typed reads and MTU observations" {
    var driver = Driver{};
    var ep = driver.endpoint();
    ep.driver.gatt = .{ .profile_info = Gatt.profile, .read_value = Gatt.read, .mtu = Gatt.mtu, .observes_mtu = true };
    var ch = try sdk.open(.{ .custom = ep });
    defer ch.close();
    const ble = ch.asBle().?;
    const profile = try ble.profileInfo();
    try t.expect(std.mem.startsWith(u8, profile.write_uuid.slice(), "0000ff02-"));
    try t.expectEqual(sdk.WriteMode.ivt_ff03, profile.write_mode);
    const value = try ble.readCharacteristic(t.allocator, "ff01", .{ .timeout_ms = 250 });
    defer t.allocator.free(value);
    try t.expect(value.len == 512 and value[511] == 0xAB and driver.reads == 1);
    try t.expectError(error.NotFound, ble.readCharacteristic(t.allocator, "ff01", .{ .service_uuid = "ffff" }));
    var watch = try ble.watchMtu();
    defer watch.deinit();
    try t.expectEqual(@as(?u32, 20), (try watch.next(2000)).effective_payload);
    driver.payload.store(100, .release);
    try t.expectEqual(@as(?u32, 100), (try watch.next(2000)).max_write_payload);
    ch.close();
    try t.expectError(error.Disconnected, ble.mtu());
    watch.deinit();
    try t.expectEqual(@as(usize, 0), driver.closes);
    ep.driver.gatt.?.observes_mtu = false;
    var snapshot = try sdk.open(.{ .custom = ep });
    defer snapshot.close();
    try t.expectEqual(@as(?u32, 100), (try snapshot.asBle().?.mtu()).effective_payload);
    try t.expectError(error.Unsupported, snapshot.asBle().?.watchMtu());
}

test "cancel during custom attach disposes late handle and preserves ownership" {
    for ([_]sdk.DriverOwnership{ .borrowed, .transferred }) |ownership| {
        const control = try sdk.OpenControl.init(.{ .max_attempts = 4, .delay_ms = 0, .timeout_ms = 3000 });
        defer control.deinit();
        var driver = Driver{ .cancel_on_attach = control };
        var ep = driver.endpoint();
        ep.ownership = ownership;
        ep.open_options = .{ .control = control };
        try t.expectError(error.Cancelled, sdk.open(.{ .custom = ep }));
        try t.expect(driver.sink == null);
        try t.expectError(error.Cancelled, sdk.open(.{ .custom = ep }));
        try t.expectEqual(@as(usize, 1), driver.detaches);
        try t.expectEqual(@as(usize, @intFromBool(ownership == .transferred)), driver.closes);
    }
}

test "an expired custom attach cleans up its late channel exactly once" {
    for ([_]sdk.DriverOwnership{ .borrowed, .transferred }) |ownership| {
        var driver = Driver{ .attach_delay_ns = 150 * std.time.ns_per_ms };
        var ep = driver.endpoint();
        ep.ownership = ownership;
        ep.open_options = .{ .retry = .{ .max_attempts = 3, .delay_ms = 0, .timeout_ms = 100 } };
        try t.expectError(error.Timeout, sdk.open(.{ .custom = ep }));
        try t.expect(driver.sink == null);
        try t.expectEqual(@as(usize, 1), driver.detaches);
        try t.expectEqual(@as(usize, @intFromBool(ownership == .transferred)), driver.closes);
    }
}
