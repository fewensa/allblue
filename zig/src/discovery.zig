const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const Transport = @import("types.zig").Transport;
const Endpoint = @import("endpoint.zig").Endpoint;
const ALLBlueDevice = @import("device.zig").ALLBlueDevice;
const Allocator = std.mem.Allocator;

pub const DiscoverSubscription = struct {
    raw: ?*c.allblue_discoverer_t,
    pub fn cancel(self: *DiscoverSubscription) void {
        const handle = self.raw orelse return;
        self.raw = null;
        c.allblue_discover_stop(handle);
    }
};

const Filter = *const fn (ALLBlueDevice) bool;

fn filterDevice(raw: [*c]const c.allblue_device_t, user: ?*anyopaque) callconv(.c) u8 {
    const predicate: *const Filter = @ptrCast(@alignCast(user));
    return @intFromBool(predicate.*(ALLBlueDevice.borrowed(@ptrCast(raw))));
}

pub const ALLBlue = struct {
    pub const accessStatus = @import("access.zig").accessStatus;
    pub const requestAccess = @import("access.zig").requestAccess;
    pub const accessStatusWithOptions = @import("access.zig").accessStatusWithOptions;
    pub const requestAccessWithOptions = @import("access.zig").requestAccessWithOptions;
    pub const isDiscovering = @import("discovery_state.zig").isDiscovering;
    pub const watchDiscoveryState = @import("discovery_state.zig").watchDiscoveryState;
    pub const open = Endpoint.open;
    pub const discoverNet = @import("net_discovery.zig").discoverNet;

    pub fn openWithOptions(endpoint: Endpoint, options: @import("open_options.zig").OpenOptions) errors.Error!@import("channel.zig").Channel {
        var request = endpoint;
        switch (request) {
            inline else => |*ep| ep.open_options = options,
        }
        return request.open();
    }

    pub fn devices(a: Allocator, transport: Transport, filter: ?Filter) (Allocator.Error || errors.Error)![]ALLBlueDevice {
        var list: [*c]c.allblue_device_t = null;
        var count: usize = 0;
        var predicate = filter;
        try errors.check(c.allblue_devices(@intFromEnum(transport), if (filter != null) filterDevice else null, if (predicate) |*p| @ptrCast(p) else null, &list, &count));
        defer c.allblue_devices_free(list, count);
        if (count == 0) return a.alloc(ALLBlueDevice, 0);
        return copySnapshot(a, list[0..count]);
    }

    pub fn freeDevices(a: Allocator, list: []ALLBlueDevice) void {
        for (list) |d| d.deinit(a);
        a.free(list);
    }

    pub fn discoverClassic(options: ClassicDiscoveryOptions, ctx: anytype, comptime on_device: fn (@TypeOf(ctx), ALLBlueDevice) void, comptime on_complete: fn (@TypeOf(ctx)) void) errors.Error!DiscoverSubscription {
        const Callback = struct {
            fn complete(user: ?*anyopaque) callconv(.c) void {
                on_complete(@ptrCast(@alignCast(user)));
            }
            fn found(raw: [*c]const c.allblue_device_t, user: ?*anyopaque) callconv(.c) void {
                on_device(@ptrCast(@alignCast(user)), ALLBlueDevice.borrowed(@ptrCast(raw)));
            }
        };
        var handle: ?*c.allblue_discoverer_t = null;
        try errors.check(c.allblue_discover_classic(@intFromBool(options.include_cached), Callback.complete, null, Callback.found, @constCast(ctx), &handle));
        return .{ .raw = handle };
    }

    pub fn discover(transport: Transport, ctx: anytype, comptime filter: ?fn (@TypeOf(ctx), ALLBlueDevice) bool, comptime on_device: fn (@TypeOf(ctx), ALLBlueDevice) void) errors.Error!DiscoverSubscription {
        return startDiscovery(transport, false, false, ctx, filter, on_device);
    }

    pub const DiscoverOptions = struct { interactive: bool = false };

    pub fn discoverWithOptions(transport: Transport, options: DiscoverOptions, ctx: anytype, comptime filter: ?fn (@TypeOf(ctx), ALLBlueDevice) bool, comptime on_device: fn (@TypeOf(ctx), ALLBlueDevice) void) errors.Error!DiscoverSubscription {
        return startDiscovery(transport, true, options.interactive, ctx, filter, on_device);
    }

    fn startDiscovery(transport: Transport, comptime use_options: bool, interactive: bool, ctx: anytype, comptime filter: ?fn (@TypeOf(ctx), ALLBlueDevice) bool, comptime on_device: fn (@TypeOf(ctx), ALLBlueDevice) void) errors.Error!DiscoverSubscription {
        const Callback = struct {
            fn accept(raw: [*c]const c.allblue_device_t, user: ?*anyopaque) callconv(.c) u8 {
                return @intFromBool(filter.?(@ptrCast(@alignCast(user)), ALLBlueDevice.borrowed(@ptrCast(raw))));
            }
            fn found(raw: [*c]const c.allblue_device_t, user: ?*anyopaque) callconv(.c) void {
                on_device(@ptrCast(@alignCast(user)), ALLBlueDevice.borrowed(@ptrCast(raw)));
            }
        };
        var handle: ?*c.allblue_discoverer_t = null;
        const accept = if (filter != null) Callback.accept else null;
        const status = if (use_options)
            c.allblue_discover_with_options(@intFromEnum(transport), @intFromBool(interactive), accept, Callback.found, @constCast(ctx), &handle)
        else
            c.allblue_discover(@intFromEnum(transport), accept, Callback.found, @constCast(ctx), &handle);
        try errors.check(status);
        return .{ .raw = handle };
    }
};

pub fn copySnapshot(a: Allocator, raw: []const c.allblue_device_t) Allocator.Error![]ALLBlueDevice {
    const list = try a.alloc(ALLBlueDevice, raw.len);
    errdefer a.free(list);
    var completed: usize = 0;
    errdefer for (list[0..completed]) |d| d.deinit(a);
    for (raw, list) |*item, *dst| {
        dst.* = try ALLBlueDevice.borrowed(item).clone(a);
        completed += 1;
    }
    return list;
}

pub const ClassicDiscoveryOptions = struct { include_cached: bool = true };
