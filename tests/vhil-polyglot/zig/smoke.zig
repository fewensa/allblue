const std = @import("std");
const sdk = @import("allblue");
const hid = @import("allblue_hid");

const Capture = struct {
    marker: std.Thread.ResetEvent = .{},
    full: std.Thread.ResetEvent = .{},
    bytes: [257]u8 = undefined,
    count: usize = 0,

    fn receive(self: *Capture, bytes: []const u8) void {
        @memcpy(self.bytes[self.count..][0..bytes.len], bytes);
        self.count += bytes.len;
        if (self.count == 1) self.marker.set();
        if (self.count == 257) self.full.set();
    }
    fn state(_: *Capture, _: sdk.ConnectionState) void {}
    fn reject(_: *Capture, device: sdk.ALLBlueDevice) bool {
        return !isSerial(device);
    }
    fn found(_: *Capture, _: sdk.ALLBlueDevice) void {
        @panic("filtered discovery event");
    }
    fn flow(_: *Capture, _: []const u8) sdk.FlowDecision {
        return .{};
    }
};

fn isSerial(device: sdk.ALLBlueDevice) bool {
    return device.toEndpoint() == .serial;
}
fn rejectHid(_: hid.ALLBlueHidInfo) bool {
    return false;
}

fn env(key: []const u8) [:0]const u8 {
    return std.posix.getenv(key) orelse @panic("missing setting");
}
fn id(key: []const u8) u16 {
    return std.fmt.parseInt(u16, env(key), 10) catch @panic("invalid ID");
}
fn selected(info: hid.ALLBlueHidInfo) bool {
    return info.vid == id("VHIL_HID_VID") and info.pid == id("VHIL_HID_PID");
}
fn bus(kind: []const u8) !void {
    const eq = std.mem.eql;
    if (eq(u8, kind, "hid")) {
        const a = std.heap.page_allocator;
        const records = try hid.ALLBlueHidDevice.devices(a, selected);
        defer hid.ALLBlueHidDevice.freeDevices(a, records);
        try std.testing.expect(records.len == 1);
        var dev = try hid.ALLBlueHidDevice.open(records[0]);
        defer dev.close();
        const data = [_]u8{0x53} ** 64;
        try std.testing.expect(try dev.writeOutputReport(0, &data) == 64);
        var reply: [64]u8 = undefined;
        const report = try dev.readInputReport(&reply, 5000);
        try std.testing.expect(report.report_id == 0 and report.len == 64);
        try std.testing.expectEqualSlices(u8, &data, &reply);
        return;
    }
    const ble = eq(u8, kind, "ble");
    const ep: sdk.Endpoint = if (ble)
        .{ .ble = .{ .device_id = env("VHIL_BLE_ADDR") } }
    else if (eq(u8, kind, "spp"))
        .{ .classic = .{ .device_id = env("VHIL_SPP_ADDR"), .secure = false, .rfcomm_channel = if (std.posix.getenv("VHIL_RFCOMM_CHANNEL")) |n| try std.fmt.parseInt(u8, n, 10) else null } }
    else
        .{ .usb = .{ .vid = id("VHIL_USB_VID"), .pid = id("VHIL_USB_PID") } };
    var ch = try sdk.open(ep);
    defer ch.close();
    const data = [_]u8{ 0, 83, 255 };
    try ch.write(&data, if (ble) .ivt_ff03 else .default);
    var reply: [3]u8 = undefined;
    try ch.readExact(&reply, 5000);
    try std.testing.expectEqualSlices(u8, &data, &reply);
}

pub fn main() !void {
    const kind = env("VHIL_CASE");
    if (!std.mem.eql(u8, kind, "serial")) return bus(kind);
    const check = std.testing;
    const allocator = std.heap.page_allocator;
    var copy = Capture{};
    const devices = try sdk.devices(allocator, .serial, isSerial);
    defer sdk.freeDevices(allocator, devices);
    for (devices) |device| try check.expect(isSerial(device));
    var scan = try sdk.discover(.serial, &copy, Capture.reject, Capture.found);
    defer scan.cancel();
    const reports = try hid.ALLBlueHidDevice.devices(allocator, rejectHid);
    defer hid.ALLBlueHidDevice.freeDevices(allocator, reports);
    try check.expect(reports.len == 0);
    const path = std.posix.getenv("VHIL_PTY_PATH") orelse return error.MissingPath;
    var ch = try sdk.open(.{ .serial = .{ .path = path, .baud_rate = 115200 } });
    defer ch.close();
    try check.expect(ch.state() == .connected and ch.maxPacketSize() > 0);
    var watch = try ch.watch(&copy, Capture.receive);
    defer watch.cancel();
    var states = try ch.watchState(&copy, Capture.state);
    defer states.cancel();
    try ch.write(&.{0xa5}, .default);
    try copy.marker.timedWait(5 * std.time.ns_per_s);
    try check.expect(copy.bytes[0] == 0xa5);
    try ch.clearReadBuffer();
    var reply: [256]u8 = undefined;
    try check.expect(try ch.tryRead(&reply) == 0);
    try check.expect(@intFromEnum(sdk.WriteMode.custom_flow) == 1000);
    const flow = sdk.CustomFlowConfig.init(&copy, 256, 64, Capture.flow);
    try ch.setCustomFlow(&flow);
    var data: [256]u8 = undefined;
    for (&data, 0..) |*byte, i| byte.* = @intCast(i);
    try ch.write(&data, .custom_flow);
    try check.expect(try ch.read(reply[0..1], 5000) == 1);
    try ch.readExact(reply[1..], 5000);
    try check.expectEqualSlices(u8, &data, &reply);
    try copy.full.timedWait(5 * std.time.ns_per_s);
    try check.expectEqualSlices(u8, &data, copy.bytes[1..]);
}
