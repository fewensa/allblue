const std = @import("std");
const sdk = @import("allblue");
const c = sdk.c;
const t = std.testing;

const Driver = struct {
    sink: [*c]c.allblue_custom_sink_t = null,
    lengths: [16]usize = undefined,
    packets: usize = 0,

    fn from(ctx: ?*anyopaque) *Driver {
        return @ptrCast(@alignCast(ctx));
    }
    fn bind(ctx: ?*anyopaque, sink: [*c]c.allblue_custom_sink_t) callconv(.c) void {
        from(ctx).sink = sink;
    }
    fn mtu(_: ?*anyopaque) callconv(.c) usize {
        return 182;
    }
    fn ready(_: ?*anyopaque) callconv(.c) u8 {
        return 1;
    }
    fn write(ctx: ?*anyopaque, bytes: [*c]const u8, len: usize, n: [*c]usize) callconv(.c) c.allblue_status_t {
        const d = from(ctx);
        d.lengths[d.packets] = len;
        d.packets += 1;
        c.allblue_custom_sink_push_data(d.sink, bytes, len);
        n.* = len;
        return c.ALLBLUE_OK;
    }
    fn destroy(ctx: ?*anyopaque) callconv(.c) void {
        c.allblue_custom_sink_free(from(ctx).sink);
    }

    fn open(self: *Driver) !sdk.Channel {
        const table: c.allblue_custom_driver_vtable_t = .{
            .struct_size = @sizeOf(c.allblue_custom_driver_vtable_t),
            .driver_ctx = self,
            .on_bind_sink = bind,
            .max_packet_size = mtu,
            .is_write_ready = ready,
            .write_packet = write,
            .destroy = destroy,
        };
        var handle: ?*c.allblue_channel_t = null;
        try t.expectEqual(c.ALLBLUE_OK, c.allblue_open_custom(&table, 4096, c.ALLBLUE_WRITE_CHUNKED, &handle));
        return .{ .raw = handle.? };
    }
    fn flow(self: Driver, bytes: []const u8) void {
        c.allblue_custom_sink_push_flow_control(self.sink, bytes.ptr, bytes.len);
    }
};

test "default writer chunks at the driver MTU and reports oversized packets" {
    var d = Driver{};
    var ch = try d.open();
    defer ch.close();
    try t.expectEqual(sdk.ConnectionState.connected, ch.state());
    try t.expectEqual(@as(usize, 182), ch.maxPacketSize());
    const bytes = [_]u8{0x42} ** 1000;
    try t.expectError(error.PacketTooBig, ch.write(&bytes, .single_packet));
    try t.expect(sdk.lastErrorMessage().len > 0);
    try ch.writer().writeAll(&bytes);
    try t.expectEqualSlices(usize, &.{ 182, 182, 182, 182, 182, 90 }, d.lengths[0..d.packets]);
}

const Capture = struct {
    bytes: [16]u8 = undefined,
    len: usize = 0,
    state: ?sdk.ConnectionState = null,
    fn data(self: *Capture, bytes: []const u8) void {
        @memcpy(self.bytes[self.len..][0..bytes.len], bytes);
        self.len += bytes.len;
    }
    fn changed(self: *Capture, value: sdk.ConnectionState) void {
        self.state = value;
    }
};

test "broadcast-tee subscriptions survive clear and the reader distinguishes timeout from EOF" {
    var d = Driver{};
    var ch = try d.open();
    defer ch.close();
    var capture = Capture{};
    var data_sub = try ch.watch(&capture, Capture.data);
    defer data_sub.cancel();
    var state_sub = try ch.watchState(&capture, Capture.changed);
    defer state_sub.cancel();
    try ch.write("old", .single_packet);
    try ch.clearReadBuffer();
    var buf: [16]u8 = undefined;
    try t.expectEqual(@as(usize, 0), try ch.tryRead(&buf));
    try ch.write("reply", .default);
    try ch.readExact(buf[0..5], 100);
    try t.expectEqualStrings("reply", buf[0..5]);
    try t.expectEqualStrings("oldreply", capture.bytes[0..capture.len]);
    data_sub.cancel();
    data_sub.cancel();
    ch.read_timeout_ms = 5;
    try t.expectError(error.TimedOut, ch.reader().read(&buf));
    try ch.writer().print("{s}\n", .{"OK"});
    c.allblue_custom_sink_notify_state(d.sink, c.ALLBLUE_STATE_DISCONNECTED);
    try t.expectEqual(sdk.ConnectionState.disconnected, capture.state.?);
    try t.expectEqualStrings("OK", (try ch.reader().readUntilDelimiterOrEof(&buf, '\n')).?);
    try t.expectEqual(@as(?[]u8, null), try ch.reader().readUntilDelimiterOrEof(&buf, '\n'));
    try t.expectEqual(@as(usize, 8), capture.len);
}

test "packet watcher preserves incoming boundaries and unregisters on cancel" {
    const frames = [_][]const u8{ &.{ 1, 2 }, &.{ 3, 4, 5 } };
    const Packets = struct {
        count: usize = 0,
        matches: bool = true,

        fn receive(self: *@This(), packet: sdk.Packet) void {
            self.matches = self.matches and self.count < frames.len and
                std.mem.eql(u8, frames[self.count], packet.data) and
                packet.service_uuid == null and packet.characteristic_uuid == null;
            self.count += 1;
        }
    };
    var d = Driver{};
    var ch = try d.open();
    defer ch.close();
    var packets = Packets{};
    var watcher = try ch.watchPackets(&packets, Packets.receive);
    defer watcher.cancel();
    for (frames) |data| try ch.write(data, .single_packet);
    watcher.cancel();
    try ch.write("after cancel", .single_packet);
    try t.expectEqual(frames.len, packets.count);
    try t.expect(packets.matches);
}

const Parser = struct {
    calls: usize = 0,
    fn parse(self: *Parser, bytes: []const u8) sdk.FlowDecision {
        self.calls += 1;
        return switch (bytes[0]) {
            0xa5 => .{ .credit_delta = bytes[1] },
            0xa6 => .{ .new_mtu = std.mem.readInt(u16, bytes[1..3], .little) },
            else => .{},
        };
    }
};

const PendingWrite = struct {
    started: std.Thread.ResetEvent = .{},
    finished: std.Thread.ResetEvent = .{},
    result: sdk.Error!void = {},

    fn run(self: *PendingWrite, ch: *sdk.Channel, bytes: []const u8) void {
        self.started.set();
        self.result = ch.write(bytes, .custom_flow);
        self.finished.set();
    }
};

test "IVT FF03 and custom parsers control credits and packet sizes" {
    var d = Driver{};
    var ch = try d.open();
    defer ch.close();
    const bytes = [_]u8{0x42} ** 512;
    d.flow(&.{ 2, 6, 0 });
    d.flow(&.{ 1, 2 });
    try ch.write(bytes[0..11], .ivt_ff03);
    try t.expectEqualSlices(usize, &.{ 6, 5 }, d.lengths[0..d.packets]);
    try t.expectEqual(c.ALLBLUE_WRITE_CUSTOM_FLOW, @intFromEnum(sdk.WriteMode.custom_flow));
    var parser = Parser{};
    const flow = sdk.CustomFlowConfig.init(&parser, 0, 0, Parser.parse);
    try ch.setCustomFlow(&flow);
    var pending = PendingWrite{};
    const thread = try std.Thread.spawn(.{}, PendingWrite.run, .{ &pending, &ch, &bytes });
    defer thread.join();
    pending.started.wait();
    const stalled = if (pending.finished.timedWait(10 * std.time.ns_per_ms)) |_| false else |_| true;
    d.flow(&.{ 0xa6, 128, 0 });
    d.flow(&.{ 0xa5, 4 });
    pending.finished.timedWait(2 * std.time.ns_per_s) catch |err| {
        _ = c.allblue_channel_close(ch.raw);
        return err;
    };
    try pending.result;
    try t.expect(stalled);
    try t.expect(sdk.ALLBlueChannel == sdk.Channel);
    try ch.setCustomFlow(null);
    d.flow(&.{ 0xa5, 4 });
    try t.expectEqual(@as(usize, 2), parser.calls);
    try t.expectEqualSlices(usize, &.{ 128, 128, 128, 128 }, d.lengths[2..d.packets]);
}

test "all endpoint descriptors carry native sizes and sentinels" {
    const ble = (sdk.BleEndpoint{ .device_id = "peripheral", .profile = .custom }).toNative();
    try t.expectEqual(@sizeOf(c.allblue_ble_open_opts_t), ble.struct_size);
    try t.expectEqual(c.ALLBLUE_BLE_PROFILE_CUSTOM, ble.profile);
    try t.expectEqualStrings("peripheral", std.mem.span(ble.device_id));
    const classic = (sdk.ClassicEndpoint{ .device_id = "paired" }).toNative();
    try t.expectEqual(@sizeOf(c.allblue_classic_open_opts_t), classic.struct_size);
    try t.expectEqual(@as(u8, 0), classic.rfcomm_channel);
    const direct = (sdk.ClassicEndpoint{ .device_id = "paired", .rfcomm_channel = 17 }).toNative();
    try t.expectEqual(@as(u8, 17), direct.rfcomm_channel);
    const usb = (sdk.UsbEndpoint{ .vid = 2, .pid = 3 }).toNative();
    try t.expectEqual(@sizeOf(c.allblue_usb_open_opts_t), usb.struct_size);
    try t.expectEqual(@as(i32, -1), usb.android_fd);
    try t.expect(usb.device_id == null and usb.has_configuration_value == 0 and usb.has_alternate_setting == 0);
    try t.expectEqual(@as(i8, 0), usb.detach_kernel_driver);
    const selected = (sdk.UsbEndpoint{ .vid = 2, .pid = 3, .device_id = "port-2", .configuration_value = 2, .alternate_setting = 0, .detach_kernel_driver = false }).toNative();
    try t.expectEqualStrings("port-2", std.mem.span(selected.device_id));
    try t.expect(selected.has_configuration_value == 1 and selected.configuration_value == 2);
    try t.expect(selected.has_alternate_setting == 1 and selected.alternate_setting == 0);
    try t.expectEqual(@as(i8, -1), selected.detach_kernel_driver);
    const serial = (sdk.SerialEndpoint{ .path = "port" }).toNative();
    try t.expectEqual(@sizeOf(c.allblue_serial_open_opts_t), serial.struct_size);
    try t.expectEqual(@as(u8, 8), serial.data_bits);
}

test "Linux serial channel exchanges bytes with a real PTY" {
    if (@import("builtin").os.tag != .linux) return error.SkipZigTest;
    try @import("pty.zig").roundTrip();
}

test "native serial snapshot owns its results" {
    const devices = try sdk.devices(t.allocator, .serial, null);
    defer sdk.freeDevices(t.allocator, devices);
    for (devices) |device| try t.expect(device.toEndpoint() == .serial);
}

test {
    _ = @import("net.zig");
}

test "disconnect observer reads the first driver cause through close" {
    const Observer = struct {
        channel: *sdk.Channel,
        terminal_events: usize = 0,
        reason: ?sdk.DisconnectReason = null,

        fn changed(self: *@This(), state: sdk.ConnectionState) void {
            if (state == .disconnected) {
                self.terminal_events += 1;
                self.reason = self.channel.disconnectReason() catch unreachable;
            }
        }
    };
    var driver = Driver{};
    var channel = try driver.open();
    defer channel.close();
    try t.expect((try channel.disconnectReason()) == null);
    var observer = Observer{ .channel = &channel };
    var watcher = try channel.watchState(&observer, Observer.changed);
    defer watcher.cancel();
    try t.expectEqual(c.ALLBLUE_OK, c.allblue_custom_sink_disconnect(driver.sink, c.ALLBLUE_DISCONNECT_DEVICE_REMOVED));
    channel.close();
    try t.expectEqual(@as(usize, 1), observer.terminal_events);
    try t.expectEqual(sdk.DisconnectKind.device_removed, observer.reason.?.kind);
    try t.expectEqual(observer.reason, try channel.disconnectReason());
}

test "discovery watch follows a network probe through stop" {
    const watch = try sdk.ALLBlue.watchDiscoveryState(.net);
    defer watch.deinit();
    try t.expectEqual(@as(?bool, false), try watch.next(false));
    try t.expectEqual(@as(?bool, null), try watch.next(false));
    const callback = struct {
        fn receive(_: *u8, _: sdk.ALLBlueDevice) void {}
    };
    var ctx: u8 = 0;
    var scan = try sdk.ALLBlue.discoverNet(t.allocator, .{
        .udp_probes = &.{.{ .target = .{ .unicast = "127.0.0.1" }, .port = 9, .payload = "test" }},
    }, &ctx, callback.receive);
    defer scan.cancel();
    try t.expect(try sdk.ALLBlue.isDiscovering(.net));
    try t.expectEqual(@as(?bool, true), try watch.next(false));
    scan.cancel();
    try t.expectEqual(@as(?bool, false), try watch.next(false));
    watch.stop();
    try t.expectEqual(@as(?bool, null), try watch.next(true));
}

test "BLE options preserve size-versioned defaults, ordered selectors and limits" {
    var ep = sdk.BleEndpoint{ .device_id = "selected" };
    const defaults = ep.toNative();
    try t.expectEqual(@as(u16, 0), defaults.preferred_mtu);
    try t.expectEqual(@as(u32, 0), defaults.write_stall_timeout_ms);
    try t.expectEqual(@as(u8, 0), defaults.ivt_fallback_on_credit_timeout);
    try t.expectEqual(@as(u32, 0), defaults.inter_chunk_delay_ms);
    try t.expect(defaults.profile_candidates == null);
    ep.preferred_mtu = 247;
    ep.write_stall_timeout_ms = 3000;
    ep.ivt_fallback_on_credit_timeout = true;
    ep.inter_chunk_delay_ms = 8;
    ep.profile_candidates = &.{
        .{ .service = sdk.BleUuidMatch.exact("ff00"), .write = sdk.BleUuidMatch.exact("ff02") },
        .{ .service = sdk.BleUuidMatch.prefix("0000fff0-"), .write = sdk.BleUuidMatch.pattern("0000fff1-*") },
    };
    const native = ep.toNative();
    try t.expectEqual(@as(u16, 247), native.preferred_mtu);
    try t.expectEqual(@as(u32, 3000), native.write_stall_timeout_ms);
    try t.expectEqual(@as(u8, 1), native.ivt_fallback_on_credit_timeout);
    try t.expectEqual(@as(u32, 8), native.inter_chunk_delay_ms);
    try t.expectEqual(@as(usize, 2), native.profile_candidate_count);
    try t.expectEqualStrings("ff00", std.mem.span(native.profile_candidates[0].service.value));
    try t.expectEqual(@as(i32, 2), native.profile_candidates[1].write.kind);
    ep.preferred_mtu = 22;
    try t.expectError(error.InvalidArg, sdk.open(.{ .ble = ep }));
    var driver = Driver{};
    var other = try driver.open();
    defer other.close();
    try t.expect(other.asBle() == null);
}

test "MFi capability comes from the native host" {
    if (std.process.hasEnvVarConstant("ALLBLUE_MFI_FIXTURE")) return error.SkipZigTest;
    const os = @import("builtin").os.tag;
    if (os != .ios) {
        try t.expectError(error.Unsupported, sdk.ALLBlueClassic.showAccessoryPicker(60_000));
    }
    if (os != .ios and os != .macos) {
        try t.expectError(error.Unsupported, sdk.ALLBlueClassic.watchAccessories());
    }
}

test "bounded open validates its policy before using the target" {
    const ep: sdk.Endpoint = .{ .tcp = .{
        .host = "127.0.0.1",
        .port = 1,
        .open_options = .{ .retry = .{ .max_attempts = 0, .delay_ms = 0, .timeout_ms = 300 } },
    } };
    try t.expectError(error.InvalidArg, sdk.ALLBlue.open(ep));
}

test "cancelled open control is terminal on the public open path" {
    const control = try sdk.OpenControl.init(.{ .max_attempts = 3, .delay_ms = 30, .timeout_ms = 3000 });
    defer control.deinit();
    control.cancel();
    const ep: sdk.Endpoint = .{ .tcp = .{ .host = "127.0.0.1", .port = 1 } };
    try t.expectError(error.Cancelled, sdk.ALLBlue.openWithOptions(ep, .{ .control = control, .interactive = true }));
}

test {
    _ = @import("custom.zig");
}

test "access reports exact ready endpoint and unsupported selection" {
    const endpoint: sdk.Endpoint = .{ .tcp = .{ .host = "127.0.0.1", .port = 9, .read_buffer_capacity = 32 } };
    const options: sdk.AccessOptions = .{ .allocator = t.allocator };
    const passive = try sdk.ALLBlue.accessStatusWithOptions(.{ .open = endpoint }, options);
    defer passive.deinit();
    const prepared = try sdk.ALLBlue.requestAccessWithOptions(.{ .open = endpoint }, options);
    defer prepared.deinit();
    for ([_]sdk.AccessResult{ passive, prepared }) |result| {
        try t.expectEqual(sdk.AccessStatus.ready, result.status);
        try t.expectEqualStrings(endpoint.tcp.host, result.endpoint.?.tcp.host);
        try t.expectEqual(endpoint.tcp.port, result.endpoint.?.tcp.port);
        try t.expectEqual(endpoint.tcp.read_buffer_capacity, result.endpoint.?.tcp.read_buffer_capacity);
    }
    const selected = try sdk.ALLBlue.requestAccess(.{ .select = endpoint });
    defer selected.deinit();
    try t.expectEqual(sdk.AccessStatus.unsupported, selected.status);
    try t.expect(selected.endpoint == null);
}

test "access honours cancelled and expired native control" {
    const cancelled = try sdk.OpenControl.init(null);
    defer cancelled.deinit();
    cancelled.cancel();
    const result = try sdk.ALLBlue.requestAccessWithOptions(.{ .discover = .net }, .{ .control = cancelled });
    defer result.deinit();
    try t.expectEqual(sdk.AccessStatus.cancelled, result.status);
    try t.expect(result.endpoint == null);

    const expired = try sdk.OpenControl.init(.{ .max_attempts = 1, .delay_ms = 0, .timeout_ms = 1 });
    defer expired.deinit();
    std.Thread.sleep(10 * std.time.ns_per_ms);
    const timeout = try sdk.ALLBlue.requestAccessWithOptions(.{ .discover = .net }, .{ .control = expired });
    defer timeout.deinit();
    try t.expectEqual(sdk.AccessStatus.timeout, timeout.status);
}

test "access owns prepared Linux descriptor" {
    if (@import("builtin").os.tag != .linux) return error.SkipZigTest;
    const posix = std.posix;
    const input = try posix.open("/dev/null", .{}, 0);
    var input_open = true;
    defer if (input_open) posix.close(input);
    const endpoint: sdk.Endpoint = .{ .usb = .{ .vid = 0x1209, .pid = 1, .device_id = "captured-attachment", .android_fd = input } };
    const result = try sdk.ALLBlue.requestAccessWithOptions(.{ .open = endpoint }, .{ .allocator = t.allocator });
    var result_owned = true;
    defer if (result_owned) result.deinit();
    try t.expectEqual(sdk.AccessStatus.ready, result.status);
    const target = result.endpoint.?.usb;
    try t.expectEqualStrings(endpoint.usb.device_id.?, target.device_id.?);
    try t.expect(target.android_fd >= 0 and target.android_fd != input);
    posix.close(input);
    input_open = false;
    const linux = std.os.linux;
    try t.expectEqual(@as(usize, 1), linux.fcntl(target.android_fd, 1, 0)); // F_GETFD and FD_CLOEXEC.
    result.deinit();
    result_owned = false;
    try t.expectEqual(linux.E.BADF, linux.E.init(linux.fcntl(target.android_fd, 1, 0)));
}

test "MFi fixture selects and opens the exact accessory" {
    if (!std.process.hasEnvVarConstant("ALLBLUE_MFI_FIXTURE")) return error.SkipZigTest;
    try t.expectError(error.Cancelled, sdk.ALLBlueClassic.showAccessoryPicker(3_000));
    {
        const watch = try sdk.ALLBlueClassic.watchAccessories();
        defer watch.deinit();
        defer watch.stop();
        try sdk.ALLBlueClassic.showAccessoryPicker(3_000);
        for ([_]bool{ true, false }) |attached| {
            const event = (try watch.next(t.allocator, true)).?;
            defer event.deinit(t.allocator);
            try t.expectEqual(attached, event.attached);
            try t.expectEqualStrings("73", event.device.id);
            try t.expectEqualStrings("com.example.meter", std.mem.span(event.device.detail.classic.service_uuids[0]));
        }
        const devices = try sdk.ALLBlue.devices(t.allocator, .classic, null);
        defer sdk.ALLBlue.freeDevices(t.allocator, devices);
        try t.expectEqual(@as(usize, 1), devices.len);
        try t.expectEqualStrings("73", devices[0].id);
        var channel = try sdk.ALLBlue.openWithOptions(.{ .classic = .{
            .device_id = devices[0].id,
            .mfi_protocol = "com.example.meter",
        } }, .{ .interactive = false });
        defer channel.close();
        try channel.write("A", .default);
        var echo: [1]u8 = undefined;
        try channel.readExact(&echo, 2_000);
        try t.expectEqualStrings("A", &echo);
    }
    const reopened = try sdk.ALLBlueClassic.watchAccessories();
    defer reopened.deinit();
    reopened.stop();
}

test {
    _ = @import("pairing.zig");
}


test "Local Network access outside an app host" {
    const passive = try sdk.ALLBlue.accessStatus(.local_network);
    defer passive.deinit();
    const requested = try sdk.ALLBlue.requestAccess(.local_network);
    defer requested.deinit();
    try std.testing.expectEqual(sdk.AccessStatus.unsupported, passive.status);
    try std.testing.expectEqual(sdk.AccessStatus.unsupported, requested.status);
    try std.testing.expect(passive.endpoint == null and requested.endpoint == null);
}

test "capability mask contains only concrete transports" {
    const mask = sdk.supportedTransports();
    try t.expectEqual(@as(u32, 0), mask & 1);
    try t.expect(sdk.supportsTransport(.all));
    try t.expect(sdk.supportsTransport(.net));
    try t.expectEqual(mask & c.ALLBLUE_TRANSPORT_MASK_USB != 0, sdk.supportsTransport(.usb));
}
