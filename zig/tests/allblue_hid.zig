const std = @import("std");
const hid = @import("allblue_hid");
const c = hid.c;
const t = std.testing;

const Driver = struct {
    sink: ?*c.allblue_hid_input_sink_t = null,
    feature_id: ?u8 = null,
    feature_byte: u8 = 0,

    fn from(ctx: ?*anyopaque) *Driver {
        return @ptrCast(@alignCast(ctx));
    }
    fn bind(ctx: ?*anyopaque, sink: ?*c.allblue_hid_input_sink_t) callconv(.c) void {
        from(ctx).sink = sink;
    }
    fn write(ctx: ?*anyopaque, id: u8, bytes: [*c]const u8, len: usize, n: [*c]usize) callconv(.c) i32 {
        n.* = len;
        return c.allblue_hid_input_sink_push(from(ctx).sink, id, bytes, len);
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
