const std = @import("std");
const sdk = @import("allblue");
const c = sdk.c;
const t = std.testing;
var token: usize = 0;
var closed: usize = 0;
const info: c.allblue_wifi_info_t = .{
    .ssid = "sample",
    .prefix_len = 24,
    .bind = .{ .local_ip = "127.0.0.1", .interface_name = "test", .interface_index = 3, .network_handle = 4 },
};
const radio: c.allblue_wifi_radio_t = .{ .bssid = "01:23:45:67:89:ab", .rssi_dbm = -42, .has_rssi = 1, .frequency_mhz = 2412, .band = 1, .has_timestamp = 1, .seen_timestamp_ms = 0 };
export fn allblue_wifi_access_point_radio(_: [*c]const c.allblue_wifi_access_point_t) [*c]const c.allblue_wifi_radio_t {
    return &radio;
}
export fn allblue_wifi_info_radio(_: [*c]const c.allblue_wifi_info_t) [*c]const c.allblue_wifi_radio_t {
    return &radio;
}
export fn allblue_wifi_scan(_: u32, cb: c.allblue_wifi_scan_fn, ctx: ?*anyopaque) c.allblue_status_t {
    cb.?(&.{ .ssid = "sample", .security = 3 }, ctx);
    return c.ALLBLUE_OK;
}
export fn allblue_wifi_current(cb: c.allblue_wifi_info_fn, ctx: ?*anyopaque) c.allblue_status_t {
    cb.?(&info, ctx);
    return c.ALLBLUE_OK;
}
export fn allblue_wifi_connect(cfg: [*c]const c.allblue_wifi_config_t, cb: c.allblue_wifi_info_fn, ctx: ?*anyopaque, out: *?*c.allblue_wifi_session_t) c.allblue_status_t {
    if (cfg.*.cancellation != null) return -11;
    std.debug.assert(cfg.*.match_prefix == 1 and cfg.*.persistent == 0 and cfg.*.security == 1);
    cb.?(&info, ctx);
    out.* = @ptrCast(&token);
    return c.ALLBLUE_OK;
}
export fn allblue_wifi_session_close(_: ?*c.allblue_wifi_session_t) c.allblue_status_t {
    closed += 1;
    return c.ALLBLUE_OK;
}
fn scan(a: std.mem.Allocator) !void {
    const points = try sdk.WifiHotspot.scanAccessPoints(a, 10);
    defer sdk.WifiHotspot.freeAccessPoints(a, points);
    try t.expectEqual(sdk.WifiSecurity.unsupported, points[0].security);
    try t.expectEqualStrings("sample", points[0].ssid);
    try t.expectEqualStrings("01:23:45:67:89:ab", points[0].bssid.?);
    try t.expectEqual(sdk.WifiBand.band_2_ghz, points[0].band);
    try t.expectEqual(@as(?u64, 0), points[0].seen_timestamp_ms);
}
fn current(a: std.mem.Allocator) !void {
    const i = (try sdk.WifiHotspot.currentNetwork(a)).?;
    defer i.deinit(a);
    try t.expectEqualStrings("test", i.bind.interface_name.?);
}
fn connect(a: std.mem.Allocator) !void {
    const before = closed;
    defer std.debug.assert(closed == before + 1);
    var session = try sdk.WifiHotspot.connect(a, .{ .ssid = .{ .prefix = "sam" }, .security = .wpa2_personal });
    try t.expectEqualStrings("sample", session.info.ssid);
    try session.close();
    try session.close();
}
test "hotspot callbacks and session ownership survive allocation failures" {
    try t.checkAllAllocationFailures(t.allocator, scan, .{});
    try t.checkAllAllocationFailures(t.allocator, current, .{});
    try t.checkAllAllocationFailures(t.allocator, connect, .{});
}

test "hotspot distinguishes a cancelled join and unsupported security" {
    try t.expectError(error.Cancelled, sdk.WifiHotspot.connect(t.allocator, .{ .ssid = .{ .exact = "test" }, .cancellation = .{ .raw = @ptrCast(&token) } }));
    try t.expectError(error.Unsupported, sdk.WifiHotspot.connect(t.allocator, .{ .ssid = .{ .exact = "test" }, .security = .unsupported }));
}
