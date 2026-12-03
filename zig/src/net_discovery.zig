const std = @import("std");
const c = @import("c.zig").abi;
const net = @import("net.zig");
const errors = @import("error.zig");
const Device = @import("device.zig").ALLBlueDevice;
const DiscoverSubscription = @import("discovery.zig").DiscoverSubscription;

pub const UdpProbeTarget = union(enum(i32)) { subnet_broadcast, global_broadcast, multicast: [:0]const u8, unicast: [:0]const u8 };
pub const UdpProbeSpec = struct {
    target: UdpProbeTarget = .subnet_broadcast,
    port: u16,
    payload: []const u8,
    interval_ms: u32 = 1000,
    local_port: ?u16 = null,
    response_port: u16 = 0,
};
pub const TcpCandidate = struct { host: [:0]const u8, port: u16 };
pub const NetDiscoveryOptions = struct {
    bind: ?net.NetworkBinding = null,
    deduplicate_responses: bool = true,
    udp_probes: []const UdpProbeSpec = &.{},
    mdns_service_types: []const [:0]const u8 = &.{},
    tcp_candidates: []const TcpCandidate = &.{},
    mdns_destination: ?[:0]const u8 = null,
};

/// Devices are borrowed during on_device. Clone a device to retain it.
/// The context must remain live until cancellation has drained callbacks.
pub fn discoverNet(a: std.mem.Allocator, opts: NetDiscoveryOptions, ctx: anytype, comptime on_device: fn (@TypeOf(ctx), Device) void) !DiscoverSubscription {
    const probes = try a.alloc(c.allblue_udp_probe_t, opts.udp_probes.len);
    defer a.free(probes);
    for (opts.udp_probes, probes) |p, *v| {
        v.* = .{
            .target = @intFromEnum(p.target),
            .port = p.port,
            .response_port = p.local_port orelse p.response_port,
            .interval_ms = p.interval_ms,
            .payload = p.payload.ptr,
            .payload_len = p.payload.len,
            .host = switch (p.target) {
                .multicast, .unicast => |s| s.ptr,
                else => null,
            },
        };
    }
    const services = try a.alloc([*c]const u8, opts.mdns_service_types.len);
    defer a.free(services);
    for (opts.mdns_service_types, services) |s, *v| v.* = s.ptr;
    const candidates = try a.alloc(c.allblue_net_candidate_t, opts.tcp_candidates.len);
    defer a.free(candidates);
    for (opts.tcp_candidates, candidates) |ep, *v| v.* = .{ .host = ep.host.ptr, .port = ep.port };
    const b = if (opts.bind) |v| v.native() else null;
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
    };
    const Callback = struct {
        fn found(p: [*c]const c.allblue_net_detail_t, user: ?*anyopaque) callconv(.c) void {
            var d = net.NetDetail.borrowed(p.*);
            d.service_instance_name = net.string(c.allblue_net_service_instance_name(p));
            const name = if (d.service_instance_name) |s| (if (s.len != 0) s else d.hostname) else d.hostname;
            // N01 supplies a resolved numeric IP address for every discovery method.
            var buf: [128]u8 = undefined;
            const id = std.fmt.bufPrintZ(&buf, "{s}://{s}:{d}", .{ @tagName(d.protocol), d.host, d.port }) catch unreachable;
            on_device(@ptrCast(@alignCast(user)), .{ .id = id, .name = name, .transport = .net, .detail = .{ .net = d } });
        }
    };
    var handle: ?*c.allblue_discoverer_t = null;
    try errors.check(c.allblue_discover_net(&raw, Callback.found, @constCast(ctx), &handle));
    return .{ .raw = handle };
}
