const std = @import("std");
const Allocator = std.mem.Allocator;
const c = @import("c.zig").abi;
const net = @import("net.zig");
const errors = @import("error.zig");

pub const WifiSecurity = enum(i32) { open, wpa2_personal, wpa3_personal, unsupported = 3 };
pub const SsidMatch = union(enum) { exact: [:0]const u8, prefix: [:0]const u8 };
pub const WifiAccessPoint = struct {
    ssid: [:0]const u8,
    security: WifiSecurity,
    bssid: ?[:0]const u8 = null,
    rssi_dbm: ?i16 = null,
    frequency_mhz: ?u32 = null,
    seen_timestamp_ms: ?u64 = null,
    band: WifiBand = .unknown,
};
pub const WifiHotspotConfig = struct { ssid: SsidMatch, passphrase: ?[:0]const u8 = null, security: WifiSecurity = .open, join_once: bool = true, timeout_ms: u32 = 0, cancellation: ?WifiConnectToken = null,
    pub fn native(cfg: WifiHotspotConfig) c.allblue_wifi_config_t {
        return .{
            .struct_size = @sizeOf(c.allblue_wifi_config_t),
            .ssid = switch (cfg.ssid) {
                inline else => |s| s.ptr,
            },
            .match_prefix = @intFromBool(cfg.ssid == .prefix),
            .persistent = @intFromBool(!cfg.join_once),
            .security = @intFromEnum(cfg.security),
            .passphrase = net.ptr(cfg.passphrase),
            .timeout_ms = cfg.timeout_ms,
            .cancellation = if (cfg.cancellation) |token| token.raw else null,
        };
    }
};
pub const WifiHotspotInfo = struct {
    bssid: ?[:0]const u8 = null,
    rssi_dbm: ?i16 = null,
    frequency_mhz: ?u32 = null,
    seen_timestamp_ms: ?u64 = null,
    band: WifiBand = .unknown,
    ssid: [:0]const u8,
    prefix_len: u8,
    gateway_ip: ?[:0]const u8,
    bind: net.NetworkBinding,
    fn copy(a: Allocator, p: [*c]const c.allblue_wifi_info_t) !WifiHotspotInfo {
        const i = p.*;
        const ssid = try a.dupeZ(u8, std.mem.span(i.ssid));
        errdefer a.free(ssid);
        const gateway = try net.copyString(a, net.string(i.gateway_ip));
        errdefer if (gateway) |s| a.free(s);
        var result = WifiHotspotInfo{
            .ssid = ssid,
            .gateway_ip = gateway,
            .prefix_len = i.prefix_len,
            .bind = try net.NetworkBinding.borrowed(i.bind).clone(a),
        };
        errdefer result.bind.deinit(a);
        try copyRadio(a, &result, c.allblue_wifi_info_radio(p));
        return result;
    }
    pub fn deinit(self: WifiHotspotInfo, a: Allocator) void {
        a.free(self.ssid);
        if (self.bssid) |b| a.free(b);
        if (self.gateway_ip) |s| a.free(s);
        self.bind.deinit(a);
    }
};
fn copyRadio(a: Allocator, dst: anytype, raw: [*c]const c.allblue_wifi_radio_t) !void {
    if (raw == null) return;
    dst.bssid = try net.copyString(a, net.string(raw.*.bssid));
    dst.rssi_dbm = if (raw.*.has_rssi != 0) raw.*.rssi_dbm else null;
    dst.frequency_mhz = if (raw.*.frequency_mhz != 0) raw.*.frequency_mhz else null;
    dst.seen_timestamp_ms = if (raw.*.has_timestamp != 0) raw.*.seen_timestamp_ms else null;
    dst.band = @enumFromInt(raw.*.band);
}

const InfoResult = struct {
    a: Allocator,
    result: Allocator.Error!?WifiHotspotInfo = null,
    fn receive(p: [*c]const c.allblue_wifi_info_t, ctx: ?*anyopaque) callconv(.c) void {
        const self: *InfoResult = @ptrCast(@alignCast(ctx));
        self.result = WifiHotspotInfo.copy(self.a, p) catch |err| {
            self.result = err;
            return;
        };
    }
};
pub const WifiHotspotState = enum(i32) { connected = 0, unknown = 1, lost = 2 };

pub const WifiHotspotStateWatch = struct {
    raw: *c.allblue_wifi_state_watch_t,

    pub fn next(self: WifiHotspotStateWatch, timeout_ms: u32) errors.Error!?WifiHotspotState {
        var state: i32 = -1;
        try errors.check(c.allblue_wifi_state_next(self.raw, timeout_ms, &state));
        if (state < 0) return null;
        return @enumFromInt(state);
    }

    pub fn cancel(self: WifiHotspotStateWatch) void {
        c.allblue_wifi_state_cancel(self.raw);
    }

    /// Release after all concurrent next and cancel calls have returned.
    pub fn deinit(self: WifiHotspotStateWatch) void {
        c.allblue_wifi_state_free(self.raw);
    }
};

pub const WifiHotspotSession = struct {
    a: Allocator,
    raw: ?*c.allblue_wifi_session_t,
    info: WifiHotspotInfo,
    pub fn watchState(self: *const WifiHotspotSession) errors.Error!WifiHotspotStateWatch {
        var watch: ?*c.allblue_wifi_state_watch_t = null;
        try errors.check(c.allblue_wifi_session_watch_state(self.raw, &watch));
        return .{ .raw = watch.? };
    }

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
                var point = WifiAccessPoint{ .ssid = ssid, .security = @enumFromInt(p.*.security) };
                copyRadio(self.list.allocator, &point, c.allblue_wifi_access_point_radio(p)) catch {
                    self.list.allocator.free(ssid);
                    self.failed = true;
                    return;
                };
                self.list.append(point) catch {
                    if (point.bssid) |b| self.list.allocator.free(b);
                    self.list.allocator.free(ssid);
                    self.failed = true;
                };
            }
        };
        var result = Result{ .list = std.ArrayList(WifiAccessPoint).init(a) };
        defer result.list.deinit();
        errdefer for (result.list.items) |p| {
            a.free(p.ssid);
            if (p.bssid) |b| a.free(b);
        };
        try errors.check(c.allblue_wifi_scan(timeout_ms, Result.receive, &result));
        if (result.failed) return error.OutOfMemory;
        return result.list.toOwnedSlice();
    }
    pub fn freeAccessPoints(a: Allocator, list: []WifiAccessPoint) void {
        for (list) |p| {
            a.free(p.ssid);
            if (p.bssid) |b| a.free(b);
        }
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
        if (cfg.security == .unsupported) return error.Unsupported;
        var result = InfoResult{ .a = a };
        var raw: ?*c.allblue_wifi_session_t = null;
        const opts = cfg.native();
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

pub const WifiBand = enum(u8) {
    unknown,
    band_2_ghz,
    band_5_ghz,
    band_6_ghz,
    pub fn fromFrequencyMhz(mhz: ?u32) WifiBand {
        return switch (mhz orelse 0) {
            2400...2500 => .band_2_ghz,
            4900...5900 => .band_5_ghz,
            5925...7125 => .band_6_ghz,
            else => .unknown,
        };
    }
};

pub const WifiConnectToken = struct {
    raw: *c.allblue_wifi_cancellation_t,
    pub fn init() error{OutOfMemory}!WifiConnectToken {
        return .{ .raw = c.allblue_wifi_cancellation_new() orelse return error.OutOfMemory };
    }
    pub fn cancel(self: WifiConnectToken) void {
        c.allblue_wifi_cancel(self.raw);
    }
    /// Release after pending joins and cancel calls return.
    pub fn deinit(self: WifiConnectToken) void {
        c.allblue_wifi_cancellation_free(self.raw);
    }
};
