const std = @import("std");
const Allocator = std.mem.Allocator;
const c = @import("c.zig").abi;
const net = @import("net.zig");
const errors = @import("error.zig");

pub const WifiSecurity = enum(i32) { open, wpa2_personal, wpa3_personal };
pub const SsidMatch = union(enum) { exact: [:0]const u8, prefix: [:0]const u8 };
pub const WifiAccessPoint = struct { ssid: [:0]const u8, security: WifiSecurity };
pub const WifiHotspotConfig = struct { ssid: SsidMatch, passphrase: ?[:0]const u8 = null, security: WifiSecurity = .open, join_once: bool = true, timeout_ms: u32 = 0 };
pub const WifiHotspotInfo = struct {
    ssid: [:0]const u8,
    prefix_len: u8,
    gateway_ip: ?[:0]const u8,
    bind: net.NetworkBinding,
    fn copy(a: Allocator, i: c.allblue_wifi_info_t) !WifiHotspotInfo {
        const ssid = try a.dupeZ(u8, std.mem.span(i.ssid));
        errdefer a.free(ssid);
        const gateway = try net.copyString(a, net.string(i.gateway_ip));
        errdefer if (gateway) |s| a.free(s);
        return .{
            .ssid = ssid,
            .gateway_ip = gateway,
            .prefix_len = i.prefix_len,
            .bind = try net.NetworkBinding.borrowed(i.bind).clone(a),
        };
    }
    pub fn deinit(self: WifiHotspotInfo, a: Allocator) void {
        a.free(self.ssid);
        if (self.gateway_ip) |s| a.free(s);
        self.bind.deinit(a);
    }
};
const InfoResult = struct {
    a: Allocator,
    result: Allocator.Error!?WifiHotspotInfo = null,
    fn receive(p: [*c]const c.allblue_wifi_info_t, ctx: ?*anyopaque) callconv(.c) void {
        const self: *InfoResult = @ptrCast(@alignCast(ctx));
        self.result = WifiHotspotInfo.copy(self.a, p.*) catch |err| {
            self.result = err;
            return;
        };
    }
};
pub const WifiHotspotSession = struct {
    a: Allocator,
    raw: ?*c.allblue_wifi_session_t,
    info: WifiHotspotInfo,
    pub fn close(self: *WifiHotspotSession) errors.Error!void {
        const raw = self.raw orelse return;
        self.raw = null;
        defer self.info.deinit(self.a);
        try errors.check(c.allblue_wifi_session_close(raw));
    }
};
pub const WifiHotspot = struct {
    pub fn scanAccessPoints(a: Allocator, timeout_ms: u32) ![]WifiAccessPoint {
        const Result = struct {
            list: std.ArrayList(WifiAccessPoint),
            failed: bool = false,
            fn receive(p: [*c]const c.allblue_wifi_access_point_t, ctx: ?*anyopaque) callconv(.c) void {
                const self: *@This() = @ptrCast(@alignCast(ctx));
                if (self.failed) return;
                const ssid = self.list.allocator.dupeZ(u8, std.mem.span(p.*.ssid)) catch {
                    self.failed = true;
                    return;
                };
                self.list.append(.{ .ssid = ssid, .security = @enumFromInt(p.*.security) }) catch {
                    self.list.allocator.free(ssid);
                    self.failed = true;
                };
            }
        };
        var result = Result{ .list = std.ArrayList(WifiAccessPoint).init(a) };
        defer result.list.deinit();
        errdefer for (result.list.items) |p| a.free(p.ssid);
        try errors.check(c.allblue_wifi_scan(timeout_ms, Result.receive, &result));
        if (result.failed) return error.OutOfMemory;
        return result.list.toOwnedSlice();
    }
    pub fn freeAccessPoints(a: Allocator, list: []WifiAccessPoint) void {
        for (list) |p| a.free(p.ssid);
        a.free(list);
    }
    pub fn currentNetwork(a: Allocator) !?WifiHotspotInfo {
        var result = InfoResult{ .a = a };
        const status = c.allblue_wifi_current(InfoResult.receive, &result);
        const info = try result.result;
        errdefer if (info) |i| i.deinit(a);
        try errors.check(status);
        return info;
    }
    pub fn connect(a: Allocator, cfg: WifiHotspotConfig) !WifiHotspotSession {
        var result = InfoResult{ .a = a };
        var raw: ?*c.allblue_wifi_session_t = null;
        const opts: c.allblue_wifi_config_t = .{
            .struct_size = @sizeOf(c.allblue_wifi_config_t),
            .ssid = switch (cfg.ssid) {
                inline else => |s| s.ptr,
            },
            .match_prefix = @intFromBool(cfg.ssid == .prefix),
            .persistent = @intFromBool(!cfg.join_once),
            .security = @intFromEnum(cfg.security),
            .passphrase = net.ptr(cfg.passphrase),
            .timeout_ms = cfg.timeout_ms,
        };
        const status = c.allblue_wifi_connect(&opts, InfoResult.receive, &result, &raw);
        errdefer if (raw != null) {
            _ = c.allblue_wifi_session_close(raw);
        };
        const info = try result.result;
        errdefer if (info) |i| i.deinit(a);
        try errors.check(status);
        return .{ .a = a, .raw = raw, .info = info orelse return error.Internal };
    }
};
