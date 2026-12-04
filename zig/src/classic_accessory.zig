const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const ALLBlueDevice = @import("device.zig").ALLBlueDevice;
const Allocator = std.mem.Allocator;

pub const AccessoryEvent = struct {
    attached: bool,
    device: ALLBlueDevice,

    pub fn deinit(self: AccessoryEvent, allocator: Allocator) void {
        self.device.deinit(allocator);
    }
};

pub const AccessoryWatcher = struct {
    raw: *c.struct_allblue_accessory_watcher,

    /// Null means stopped or (when polling) empty. The caller owns a returned event.
    pub fn next(self: AccessoryWatcher, allocator: Allocator, wait: bool) (Allocator.Error || errors.Error)!?AccessoryEvent {
        var attached: u8 = 0;
        var device: [*c]c.allblue_device_t = null;
        try errors.check(c.allblue_classic_accessory_next(self.raw, @intFromBool(wait), &attached, &device));
        if (device == null) return null;
        defer c.allblue_devices_free(device, 1);
        return .{
            .attached = attached != 0,
            .device = try ALLBlueDevice.borrowed(@ptrCast(device)).clone(allocator),
        };
    }

    /// Unregister and wake a reader blocked in next().
    pub fn stop(self: AccessoryWatcher) void {
        c.allblue_classic_accessory_stop(self.raw);
    }

    /// Call once after concurrent next() and stop() calls have returned.
    pub fn deinit(self: AccessoryWatcher) void {
        c.allblue_classic_accessory_free(self.raw);
    }
};

pub const ALLBlueClassic = struct {
    /// Call off the main thread. Refresh Classic devices and select by ID after success.
    pub fn showAccessoryPicker(timeout_ms: u32) errors.Error!void {
        try errors.check(c.allblue_classic_show_accessory_picker(timeout_ms));
    }

    /// Observe subsequent events. Query Classic devices for the initial snapshot.
    pub fn watchAccessories() errors.Error!AccessoryWatcher {
        var raw: ?*c.struct_allblue_accessory_watcher = null;
        try errors.check(c.allblue_classic_watch_accessories(&raw));
        return .{ .raw = raw orelse return error.Internal };
    }
};
