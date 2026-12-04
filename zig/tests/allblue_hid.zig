const std = @import("std");
const hid = @import("allblue_hid");
const c = hid.c;
const t = std.testing;

const Driver = struct {
    sink: ?*c.allblue_hid_input_sink_t = null,
    feature_id: ?u8 = null,
    feature_byte: u8 = 0,
    short_write: bool = false,
    fail_write: bool = false,
    entered: ?*std.Thread.ResetEvent = null,
    resume_event: ?*std.Thread.ResetEvent = null,
    calls: usize = 0,

    fn from(ctx: ?*anyopaque) *Driver {
        return @ptrCast(@alignCast(ctx));
    }
    fn bind(ctx: ?*anyopaque, sink: ?*c.allblue_hid_input_sink_t) callconv(.c) void {
        from(ctx).sink = sink;
    }
    fn write(ctx: ?*anyopaque, id: u8, bytes: [*c]const u8, len: usize, n: [*c]usize) callconv(.c) i32 {
        const driver = from(ctx);
        driver.calls += 1;
        if (driver.entered) |e| e.set();
        if (driver.resume_event) |e| e.timedWait(5 * std.time.ns_per_s) catch return c.ALLBLUE_HID_ERR_TIMEOUT;
        if (driver.fail_write) {
            n.* = @min(len, 1);
            return c.ALLBLUE_HID_ERR_IO;
        }
        n.* = if (driver.short_write) len -| 1 else len;
        return c.allblue_hid_input_sink_push(driver.sink, id, bytes, n.*);
    }
    fn send(ctx: ?*anyopaque, id: u8, bytes: [*c]const u8, len: usize) callconv(.c) i32 {
        if (len != 1) return c.ALLBLUE_HID_ERR_INVALID_ARG;
        from(ctx).feature_id = id;
        from(ctx).feature_byte = bytes[0];
        return c.ALLBLUE_HID_OK;
    }
    fn get(ctx: ?*anyopaque, id: u8, buf: [*c]u8, cap: usize, n: [*c]usize) callconv(.c) i32 {
        const d = from(ctx);
        if (d.feature_id != id or cap < 1) return c.ALLBLUE_HID_ERR_INVALID_ARG;
        buf[0] = d.feature_byte;
        n.* = 1;
        return c.ALLBLUE_HID_OK;
    }
    fn destroy(ctx: ?*anyopaque) callconv(.c) void {
        c.allblue_hid_input_sink_free(from(ctx).sink);
    }

    fn open(self: *Driver) !hid.ALLBlueHidDevice {
        const table: c.allblue_hid_custom_vtable_t = .{
            .struct_size = @sizeOf(c.allblue_hid_custom_vtable_t),
            .user_data = self,
            .bind = bind,
            .write_output = write,
            .send_feature = send,
            .get_feature = get,
            .destroy = destroy,
        };
        var handle: ?*c.allblue_hid_device_t = null;
        try t.expectEqual(c.ALLBLUE_HID_OK, c.allblue_hid_open_custom(&table, &handle));
        return .{ .raw = handle.? };
    }
};

const Capture = struct {
    event: std.Thread.ResetEvent = .{},
    id: u8 = 0,
    payload: [2]u8 = undefined,
    len: usize = 0,
    fn report(self: *Capture, id: u8, bytes: []const u8) void {
        self.id = id;
        self.len = bytes.len;
        @memcpy(self.payload[0..bytes.len], bytes);
        self.event.set();
    }
};

test "report IDs zero and two stay separate from payloads on every path" {
    var driver = Driver{};
    var device = try driver.open();
    defer device.close();
    for ([_]u8{ 0, 2 }) |id| {
        var capture = Capture{};
        var sub = try device.watchInputReports(&capture, Capture.report);
        defer sub.cancel();
        const bytes = [_]u8{ 0, id + 7 };
        try t.expectEqual(bytes.len, try device.writeOutputReport(id, &bytes));
        try capture.event.timedWait(std.time.ns_per_s * 2);
        sub.cancel();
        sub.cancel();
        try t.expectEqual(id, capture.id);
        try t.expectEqualSlices(u8, &bytes, capture.payload[0..capture.len]);
        var buf: [4]u8 = undefined;
        try t.expectError(error.PacketTooBig, device.readInputReport(buf[0..1], 100));
        const report = try device.readInputReport(&buf, 100);
        try t.expectEqual(id, report.report_id);
        try t.expectEqualSlices(u8, &bytes, buf[0..report.len]);
        try device.sendFeatureReport(id, bytes[1..]);
        try t.expectEqual(@as(usize, 1), try device.getFeatureReport(id, &buf));
        try t.expectEqual(bytes[1], buf[0]);
    }
    var buf: [1]u8 = undefined;
    _ = try device.writeOutputReport(1, &.{42});
    try device.clearReadBuffer();
    try t.expectError(error.Timeout, device.readInputReport(&buf, 0));
    try t.expect(hid.lastErrorMessage().len > 0);
}

test "native HID snapshot and missing device error" {
    const devices = try hid.ALLBlueHidDevice.devices(t.allocator, null);
    defer hid.ALLBlueHidDevice.freeDevices(t.allocator, devices);
    // Opening an empty identifier exercises error translation without hardware.
    const empty = std.mem.zeroInit(hid.ALLBlueHidInfo, .{ .id = "" });
    try t.expectError(error.NotFound, hid.ALLBlueHidDevice.open(empty));
}

test "bounded HID open validates retry and honors deadline and cancellation" {
    const missing = std.mem.zeroInit(hid.ALLBlueHidInfo, .{ .id = "" });
    const retry: hid.OpenRetry = .{ .max_attempts = 2, .delay_ms = 100, .timeout_ms = 1000 };
    try t.expectError(error.NotFound, hid.ALLBlueHidDevice.openWithRetry(missing, retry));
    try t.expectError(error.InvalidArg, hid.OpenControl.init(.{ .max_attempts = 0, .delay_ms = 0, .timeout_ms = 1 }));

    const cancelled = try hid.OpenControl.init(retry);
    defer cancelled.deinit();
    cancelled.cancel();
    try t.expectError(error.Cancelled, hid.ALLBlueHidDevice.openWithControl(missing, cancelled));

    const expired = try hid.OpenControl.init(.{ .max_attempts = 2, .delay_ms = 100, .timeout_ms = 1 });
    defer expired.deinit();
    std.Thread.sleep(10 * std.time.ns_per_ms);
    try t.expectError(error.Timeout, hid.ALLBlueHidDevice.openWithControl(missing, expired));
}

test "single HID output report preserves ID, short count and unknown delivery" {
    var driver = Driver{};
    var device = try driver.open();
    defer device.close();
    const Counts = struct {
        fn submitted(ctx: ?*anyopaque) void {
            const count: *usize = @ptrCast(@alignCast(ctx));
            count.* += 1;
        }
    };
    var callbacks: usize = 0;
    for ([_]u8{ 0, 254 }) |id| {
        const payload: []const u8 = if (id == 0) "" else "abc";
        const report = try device.writeReport(id, payload, .{ .on_submitted = Counts.submitted, .context = &callbacks });
        try t.expectEqual(hid.WriteOutcome.success, report.outcome);
        try t.expectEqual(hid.WriteConfirmation.driver_accepted, report.confirmation);
        try t.expectEqual(payload.len, report.confirmed_bytes);
        try t.expect(!report.observes_submission);
        var buf: [4]u8 = undefined;
        const input = try device.readInputReport(&buf, 1000);
        try t.expectEqual(id, input.report_id);
        try t.expectEqualSlices(u8, payload, buf[0..input.len]);
    }
    try t.expectEqual(@as(usize, 0), callbacks);
    driver.short_write = true;
    const partial = try device.writeReport(1, "123", .{});
    try t.expectEqual(error.Io, partial.failure.?);
    try t.expectEqual(@as(usize, 2), partial.confirmed_bytes);
    try t.expectEqual(@as(usize, 1), partial.unsubmitted_bytes);
    driver.fail_write = true;
    const failed = try device.writeReport(1, "ab", .{});
    try t.expectEqual(hid.WriteOutcome.failure, failed.outcome);
    try t.expectEqual(@as(usize, 1), failed.confirmed_bytes);
    try t.expectEqual(@as(?usize, null), failed.submitted_unknown_bytes);
    try t.expectEqual(@as(usize, 4), driver.calls);
}

test "HID cancellation retains an active report prefix and allows later input, feature and output" {
    var entered = std.Thread.ResetEvent{};
    var resume_event = std.Thread.ResetEvent{};
    var driver = Driver{ .entered = &entered, .resume_event = &resume_event };
    var device = try driver.open();
    defer device.close();
    const Job = struct {
        device: *hid.ALLBlueHidDevice,
        result: hid.Error!hid.WriteReport = undefined,
        fn run(self: *@This()) void {
            self.result = self.device.writeReport(42, "ok", .{});
        }
    };
    var job = Job{ .device = &device };
    const worker = try std.Thread.spawn(.{}, Job.run, .{&job});
    {
        defer worker.join();
        defer resume_event.set();
        try entered.timedWait(3 * std.time.ns_per_s);
        try device.cancelWrites();
    }
    const result = try job.result;
    try t.expectEqual(hid.WriteOutcome.cancelled, result.outcome);
    try t.expectEqual(@as(usize, 2), result.confirmed_bytes);
    var buf: [3]u8 = undefined;
    const input = try device.readInputReport(&buf, 1000);
    try t.expectEqual(@as(u8, 42), input.report_id);
    try t.expectEqualStrings("ok", buf[0..input.len]);
    try device.sendFeatureReport(1, "f");
    try t.expectEqual(@as(usize, 1), try device.getFeatureReport(1, &buf));
    try t.expectEqual(hid.WriteOutcome.success, (try device.writeReport(2, "new", .{})).outcome);
}

test "arrival monitors share activity until the last release" {
    const Device = hid.ALLBlueHidDevice;
    const state = try Device.watchDiscoveryState();
    defer state.deinit();
    try t.expectEqual(@as(?bool, false), try state.next(false));
    const Ignore = struct {
        fn arrival(_: *u8, _: hid.ALLBlueHidInfo) void {}
    };
    var ctx: u8 = 0;
    var first = try Device.discover(&ctx, null, Ignore.arrival);
    defer first.cancel();
    var second = try Device.discover(&ctx, null, Ignore.arrival);
    defer second.cancel();
    try t.expectEqual(@as(?bool, true), try state.next(false));
    first.cancel();
    try t.expect(try Device.isDiscovering());
    try t.expectEqual(@as(?bool, null), try state.next(false));
    second.cancel();
    var timer = try std.time.Timer.start();
    while (true) {
        if (try state.next(false)) |active| {
            try t.expect(!active);
            break;
        }
        try t.expect(timer.read() < 3 * std.time.ns_per_s);
        std.Thread.sleep(std.time.ns_per_ms);
    }
    state.stop();
    try t.expectEqual(@as(?bool, null), try state.next(true));
}
