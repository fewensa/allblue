const std = @import("std");
const Allocator = std.mem.Allocator;
const c = @import("c.zig").abi;

pub fn string(p: [*c]const u8) ?[:0]const u8 {
    return if (p == null) null else std.mem.span(p);
}
pub fn ptr(s: ?[:0]const u8) [*c]const u8 {
    return if (s) |v| v.ptr else null;
}
pub fn copyString(a: Allocator, s: ?[:0]const u8) !?[:0]const u8 {
    return if (s) |v| try a.dupeZ(u8, v) else null;
}

pub const NetProtocol = enum(i32) { tcp, udp };
pub const NetworkBinding = struct {
    interface_name: ?[:0]const u8 = null,
    interface_index: u32 = 0,
    local_ip: ?[:0]const u8 = null,
    network_handle: u64 = 0,

    pub fn native(self: NetworkBinding) c.allblue_network_binding_t {
        return .{
            .interface_name = ptr(self.interface_name),
            .interface_index = self.interface_index,
            .local_ip = ptr(self.local_ip),
            .network_handle = self.network_handle,
        };
    }
    pub fn borrowed(b: c.allblue_network_binding_t) NetworkBinding {
        return .{
            .interface_name = string(b.interface_name),
            .interface_index = b.interface_index,
            .local_ip = string(b.local_ip),
            .network_handle = b.network_handle,
        };
    }
    pub fn clone(self: NetworkBinding, a: Allocator) !NetworkBinding {
        var b = self;
        b.interface_name = try copyString(a, self.interface_name);
        errdefer if (b.interface_name) |s| a.free(s);
        b.local_ip = try copyString(a, self.local_ip);
        return b;
    }
    pub fn deinit(self: NetworkBinding, a: Allocator) void {
        if (self.interface_name) |s| a.free(s);
        if (self.local_ip) |s| a.free(s);
    }
};
const OpenNative = struct {
    options: @import("open_options.zig").OpenOptions,
    out: *?*c.allblue_channel_t,

    fn call(self: OpenNative, kind: i32, opts: *const anyopaque) c.allblue_status_t {
        return self.options.open(kind, opts, self.out);
    }
};

pub const TcpKeepalive = struct { idle_seconds: u32 = 0, interval_seconds: u32 = 0, retries: u32 = 0 };
pub const TcpEndpoint = struct {
    open_options: @import("open_options.zig").OpenOptions = .{},
    host: [:0]const u8,
    port: u16,
    bind: ?NetworkBinding = null,
    wifi: ?@import("hotspot.zig").WifiHotspotConfig = null,
    connect_timeout_ms: u32 = 0,
    nodelay: bool = true,
    keepalive: ?TcpKeepalive = .{},
    read_buffer_capacity: usize = 0,
    overflow_policy: @import("types.zig").OverflowPolicy = .default,
    recv_buffer_size: usize = 0,
    send_buffer_size: usize = 0,

    pub fn open(self: TcpEndpoint, out: *?*c.allblue_channel_t) c.allblue_status_t {
        return self.withNative(OpenNative{ .options = self.open_options, .out = out });
    }

    pub fn withNative(self: TcpEndpoint, apply: anytype) c.allblue_status_t {
        const k = self.keepalive orelse TcpKeepalive{};
        const b = if (self.bind) |v| v.native() else null;
        const wifi = if (self.wifi) |cfg| cfg.native() else null;
        const opts: c.allblue_tcp_endpoint_t = .{
            .struct_size = @sizeOf(c.allblue_tcp_endpoint_t),
            .host = self.host.ptr,
            .port = self.port,
            .bind = if (b) |*v| v else null,
            .wifi = if (wifi) |*v| v else null,
            .enable_nagle = @intFromBool(!self.nodelay),
            .disable_keepalive = @intFromBool(self.keepalive == null),
            .connect_timeout_ms = self.connect_timeout_ms,
            .keepalive_idle_secs = k.idle_seconds,
            .keepalive_interval_secs = k.interval_seconds,
            .keepalive_retries = k.retries,
            .read_buffer_capacity = self.read_buffer_capacity,
            .overflow_policy = @intFromEnum(self.overflow_policy),
            .recv_buffer_size = self.recv_buffer_size,
            .send_buffer_size = self.send_buffer_size,
        };
        return apply.call(5, &opts);
    }
};
pub const UdpEndpoint = struct {
    open_options: @import("open_options.zig").OpenOptions = .{},
    remote_host: [:0]const u8 = "",
    remote_port: u16 = 0,
    bind: ?NetworkBinding = null,
    wifi: ?@import("hotspot.zig").WifiHotspotConfig = null,
    local_port: u16 = 0,
    max_datagram_size: u16 = 0,
    broadcast: bool = false,
    multicast_group: ?[:0]const u8 = null,
    pub fn open(self: UdpEndpoint, out: *?*c.allblue_channel_t) c.allblue_status_t {
        return self.withNative(OpenNative{ .options = self.open_options, .out = out });
    }

    pub fn withNative(self: UdpEndpoint, apply: anytype) c.allblue_status_t {
        const b = if (self.bind) |v| v.native() else null;
        const wifi = if (self.wifi) |cfg| cfg.native() else null;
        const opts: c.allblue_udp_endpoint_t = .{
            .struct_size = @sizeOf(c.allblue_udp_endpoint_t),
            .remote_host = self.remote_host.ptr,
            .remote_port = self.remote_port,
            .bind = if (b) |*v| v else null,
            .wifi = if (wifi) |*v| v else null,
            .local_port = self.local_port,
            .max_datagram_size = self.max_datagram_size,
            .broadcast = @intFromBool(self.broadcast),
            .multicast_group = ptr(self.multicast_group),
        };
        return apply.call(6, &opts);
    }
};

/// Same layout as the C record so callbacks can borrow the complete TXT list.
pub const TxtRecord = extern struct {
    key: [*:0]const u8,
    data: [*c]const u8,
    length: usize,
    pub fn value(self: TxtRecord) []const u8 {
        return if (self.length == 0) &.{} else self.data[0..self.length];
    }
};

pub const NetDetail = struct {
    host: [:0]const u8,
    port: u16,
    protocol: NetProtocol,
    bind: NetworkBinding = .{},
    service_instance_name: ?[:0]const u8 = null,
    hostname: ?[:0]const u8 = null,
    service_type: ?[:0]const u8 = null,
    txt_records: []const TxtRecord = &.{},
    raw_probe_response: []const u8 = &.{},

    pub fn borrowed(d: c.allblue_net_detail_t) NetDetail {
        return .{ .host = std.mem.span(d.host), .port = d.port, .protocol = @enumFromInt(d.protocol), .bind = NetworkBinding.borrowed(d.bind), .hostname = string(d.hostname), .service_type = string(d.service_type), .raw_probe_response = if (d.raw_probe_length == 0) &.{} else d.raw_probe_response[0..d.raw_probe_length], .txt_records = if (d.txt_count == 0) &.{} else @as([*]const TxtRecord, @ptrCast(d.txt_records))[0..d.txt_count] };
    }
    pub fn clone(self: NetDetail, a: Allocator) !NetDetail {
        var n = self;
        n.host = try a.dupeZ(u8, self.host);
        errdefer a.free(n.host);
        n.bind = try self.bind.clone(a);
        errdefer n.bind.deinit(a);
        n.service_instance_name = try copyString(a, self.service_instance_name);
        errdefer if (n.service_instance_name) |s| a.free(s);
        n.hostname = try copyString(a, self.hostname);
        errdefer if (n.hostname) |s| a.free(s);
        n.service_type = try copyString(a, self.service_type);
        errdefer if (n.service_type) |s| a.free(s);
        n.raw_probe_response = try a.dupe(u8, self.raw_probe_response);
        errdefer a.free(n.raw_probe_response);
        const records = try a.alloc(TxtRecord, self.txt_records.len);
        errdefer a.free(records);
        var copied: usize = 0;
        errdefer for (records[0..copied]) |r| freeRecord(a, r);
        for (records, self.txt_records) |*dst, r| {
            const key = try a.dupeZ(u8, std.mem.span(r.key));
            errdefer a.free(key);
            const bytes = try a.dupe(u8, r.value());
            dst.* = .{ .key = key.ptr, .data = bytes.ptr, .length = bytes.len };
            copied += 1;
        }
        n.txt_records = records;
        return n;
    }
    fn freeRecord(a: Allocator, r: TxtRecord) void {
        a.free(std.mem.span(r.key));
        a.free(r.value());
    }
    pub fn deinit(self: NetDetail, a: Allocator) void {
        a.free(self.host);
        self.bind.deinit(a);
        if (self.service_instance_name) |s| a.free(s);
        if (self.hostname) |s| a.free(s);
        if (self.service_type) |s| a.free(s);
        a.free(self.raw_probe_response);
        for (self.txt_records) |r| freeRecord(a, r);
        a.free(self.txt_records);
    }
};
