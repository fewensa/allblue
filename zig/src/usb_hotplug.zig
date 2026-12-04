const std = @import("std");
const c = @import("c.zig").abi;
const Device = @import("device.zig").ALLBlueDevice;
const check = @import("error.zig").check;
pub const Kind = enum(i32) { attached = 1, permission_granted = 2, detached = 3 };
pub const Event = struct { kind: Kind, device: Device };

pub const Watcher = struct {
    handle: ?*c.allblue_usb_hotplug_t,

    /// The caller owns the returned device and releases it with device.deinit.
    pub fn next(self: Watcher, allocator: std.mem.Allocator, timeout_ms: u32) !?Event {
        var row: [*c]c.allblue_device_t = null;
        var kind: i32 = 0;
        try check(c.allblue_usb_hotplug_next(self.handle, timeout_ms, &kind, &row));
        if (row == null) return null;
        defer c.allblue_devices_free(row, 1);
        return .{ .kind = try std.meta.intToEnum(Kind, kind), .device = try Device.borrowed(row).clone(allocator) };
    }
    pub fn close(self: *Watcher) void {
        c.allblue_usb_hotplug_close(self.handle);
        self.handle = null;
    }
};
pub fn watch() !Watcher {
    var handle: ?*c.allblue_usb_hotplug_t = null;
    try check(c.allblue_usb_watch_hotplug(&handle));
    return .{ .handle = handle };
}
