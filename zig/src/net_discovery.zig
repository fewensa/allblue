const std = @import("std");
const c = @import("c.zig").abi;
const net = @import("net.zig");
const errors = @import("error.zig");
const Device = @import("device.zig").ALLBlueDevice;
const DiscoverSubscription = @import("discovery.zig").DiscoverSubscription;

pub const UdpProbeTarget = union(enum(i32)) {
    subnet_broadcast,
    global_broadcast,
    multicast: [:0]const u8,
    unicast: [:0]const u8,
    directed_broadcast: [:0]const u8,
    host_sweep: struct { cidr: [:0]const u8, max_hosts: u16 },
};
pub const UdpProbeSpec = struct {
    target: UdpProbeTarget = .subnet_broadcast,
    port: u16,
    payload: []const u8,
    interval_ms: u32 = 1000,
    start_after_ms: u32 = 0,
    local_port: ?u16 = null,
    response_port: u16 = 0,
};
pub const TcpCandidate = struct { host: [:0]const u8, port: u16 };
pub const NetDiscoveryOptions = struct {
    bind: ?net.NetworkBinding = null,
    deduplicate_responses: bool = true,
    stop_udp_on_first_match: bool = false,
    interactive: bool = false,
    udp_probes: []const UdpProbeSpec = &.{},
    mdns_service_types: []const [:0]const u8 = &.{},
    tcp_candidates: []const TcpCandidate = &.{},
    mdns_destination: ?[:0]const u8 = null,
};

pub const NetInterfaceKind = enum { unknown, wifi, ethernet, cellular, loopback, tunnel };
pub const NetInterface = struct {
    bind: net.NetworkBinding,
    prefix_len: u8,
    kind: NetInterfaceKind,
};

pub fn interfaces(a: std.mem.Allocator) ![]NetInterface {
    const Result = struct {
        allocator: std.mem.Allocator,
        rows: std.ArrayList(NetInterface),
        failed: bool = false,
        fn receive(p: [*c]const c.allblue_net_interface_t, user: ?*anyopaque) callconv(.c) void {
            const self: *@This() = @ptrCast(@alignCast(user));
            if (self.failed) return;
            const bind = net.NetworkBinding.borrowed(p.*.bind).clone(self.allocator) catch {
                self.failed = true;
                return;
            };
            const kind = std.meta.intToEnum(NetInterfaceKind, p.*.kind) catch .unknown;
            self.rows.append(.{ .bind = bind, .prefix_len = p.*.prefix_len, .kind = kind }) catch {
                bind.deinit(self.allocator);
                self.failed = true;
            };
        }
    };
    var result = Result{ .allocator = a, .rows = std.ArrayList(NetInterface).init(a) };
    defer result.rows.deinit();
    errdefer for (result.rows.items) |row| row.bind.deinit(a);
    try errors.check(c.allblue_net_interfaces(Result.receive, &result));
    if (result.failed) return error.OutOfMemory;
    return result.rows.toOwnedSlice();
}

pub fn freeInterfaces(a: std.mem.Allocator, rows: []NetInterface) void {
    for (rows) |row| row.bind.deinit(a);
    a.free(rows);
}

pub fn NetDiscoveryObserver(comptime Context: type) type {
    return struct {
        on_device: fn (Context, Device) void,
        filter: ?fn (Context, Device) bool = null,
        on_finished: ?fn (Context, ?errors.Error, []const u8) void = null,
    };
}

/// Devices are borrowed during on_device. Clone a device to retain it.
/// The context must remain live until cancellation has drained callbacks.
pub fn discoverNet(a: std.mem.Allocator, opts: NetDiscoveryOptions, ctx: anytype, comptime on_device: fn (@TypeOf(ctx), Device) void) !DiscoverSubscription {
    return discoverNetWithObserver(a, opts, ctx, .{ .on_device = on_device });
}

/// The filter and terminal message are borrowed for the duration of their callbacks.
pub fn discoverNetWithObserver(a: std.mem.Allocator, opts: NetDiscoveryOptions, ctx: anytype, comptime observer: NetDiscoveryObserver(@TypeOf(ctx))) !DiscoverSubscription {
    const probes = try a.alloc(c.allblue_udp_probe_t, opts.udp_probes.len);
    defer a.free(probes);
    const schedules = try a.alloc(c.allblue_udp_schedule_t, opts.udp_probes.len);
    defer a.free(schedules);
    for (opts.udp_probes, probes, schedules) |p, *v, *schedule| {
        v.* = .{
            .target = @intFromEnum(p.target),
            .port = p.port,
            .response_port = p.local_port orelse p.response_port,
            .interval_ms = p.interval_ms,
            .payload = p.payload.ptr,
            .payload_len = p.payload.len,
            .host = switch (p.target) {
                .multicast, .unicast, .directed_broadcast => |s| s.ptr,
                .host_sweep => |sweep| sweep.cidr.ptr,
                else => null,
            },
        };
        schedule.* = .{
            .start_after_ms = p.start_after_ms,
            .max_hosts = if (p.target == .host_sweep) p.target.host_sweep.max_hosts else 0,
        };
    }
    const services = try a.alloc([*c]const u8, opts.mdns_service_types.len);
    defer a.free(services);
    for (opts.mdns_service_types, services) |s, *v| v.* = s.ptr;
    const candidates = try a.alloc(c.allblue_net_candidate_t, opts.tcp_candidates.len);
    defer a.free(candidates);
    for (opts.tcp_candidates, candidates) |ep, *v| v.* = .{ .host = ep.host.ptr, .port = ep.port };
    const b = if (opts.bind) |v| v.native() else null;
    const Callback = struct {
        fn borrowed(p: [*c]const c.allblue_net_detail_t, buffer: []u8) Device {
            var d = net.NetDetail.borrowed(p.*);
            d.service_instance_name = net.string(c.allblue_net_service_instance_name(p));
            const name = if (d.service_instance_name) |s| (if (s.len != 0) s else d.hostname) else d.hostname;
            // N01 supplies a resolved numeric IP address for every discovery method.
            const id = std.fmt.bufPrintZ(buffer, "{s}://{s}:{d}", .{ @tagName(d.protocol), d.host, d.port }) catch unreachable;
            return .{ .id = id, .name = name, .transport = .net, .detail = .{ .net = d } };
        }
        fn found(p: [*c]const c.allblue_net_detail_t, user: ?*anyopaque) callconv(.c) void {
            var buf: [128]u8 = undefined;
            observer.on_device(@ptrCast(@alignCast(user)), borrowed(p, &buf));
        }
        fn accept(p: [*c]const c.allblue_net_detail_t, user: ?*anyopaque) callconv(.c) u8 {
            var buf: [128]u8 = undefined;
            return @intFromBool(observer.filter.?(@ptrCast(@alignCast(user)), borrowed(p, &buf)));
        }
        fn finished(status: i32, message: [*c]const u8, user: ?*anyopaque) callconv(.c) void {
            const diagnostic = if (net.string(message)) |s| s else "";
            const callback = observer.on_finished.?;
            errors.check(status) catch |err| {
                callback(@ptrCast(@alignCast(user)), err, diagnostic);
                return;
            };
            callback(@ptrCast(@alignCast(user)), null, diagnostic);
        }
    };
    const raw: c.allblue_net_discovery_options_t = .{
        .struct_size = @sizeOf(c.allblue_net_discovery_options_t),
        .bind = if (b) |*v| v else null,
        .repeat_responses = @intFromBool(!opts.deduplicate_responses),
        .udp_probes = probes.ptr,
        .udp_probe_count = probes.len,
        .mdns_service_types = services.ptr,
        .mdns_service_count = services.len,
        .tcp_candidates = candidates.ptr,
        .tcp_candidate_count = candidates.len,
        .mdns_destination = net.ptr(opts.mdns_destination),
        .udp_schedules = schedules.ptr,
        .filter = if (observer.filter != null) Callback.accept else null,
        .on_finished = if (observer.on_finished != null) Callback.finished else null,
        .stop_udp_on_first_match = @intFromBool(opts.stop_udp_on_first_match),
    };
    var handle: ?*c.allblue_discoverer_t = null;
    try errors.check(c.allblue_discover_net_with_access(&raw, @intFromBool(opts.interactive), null,
        Callback.found, @constCast(ctx), &handle));
    return .{ .raw = handle };
}
