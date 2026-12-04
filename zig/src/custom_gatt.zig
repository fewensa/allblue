const std = @import("std");
const c = @import("c.zig").abi;
const ble = @import("ble.zig");
const errors = @import("error.zig");
const Bridge = @import("custom.zig").Bridge;

pub const Driver = struct {
    profile_info: *const fn (*anyopaque) errors.Error!ble.ProfileInfo,
    read_value: *const fn (*anyopaque, [:0]const u8, ?[:0]const u8, u32, []u8) errors.Error!usize,
    mtu: *const fn (*anyopaque, ?u32) errors.Error!ble.Mtu,
    observes_mtu: bool = false,
};

pub fn table(observes: bool) c.allblue_custom_gatt_t {
    return .{ .struct_size = @sizeOf(c.allblue_custom_gatt_t), .observes_mtu = @intFromBool(observes), .profile_info = profile, .read_value = read, .mtu = mtu };
}

fn profile(ctx: ?*anyopaque, out: [*c]c.allblue_ble_profile_info_t) callconv(.c) i32 {
    const driver = Bridge.from(ctx).driver;
    const value = driver.gatt.?.profile_info(driver.context) catch |err| return errors.status(err);
    const absent = [_]u8{0} ** 37;
    out.* = .{
        .service_uuid = value.service_uuid.bytes,
        .write_uuid = value.write_uuid.bytes,
        .notify_uuid = if (value.notify_uuid) |id| id.bytes else absent,
        .flow_uuid = if (value.flow_uuid) |id| id.bytes else absent,
        .write_with_response = @intFromBool(value.write_with_response),
        .write_mode = @intFromEnum(value.write_mode),
    };
    return c.ALLBLUE_OK;
}

fn read(ctx: ?*anyopaque, service: [*c]const u8, characteristic: [*c]const u8, timeout: u32, data: [*c]u8, capacity: usize, n: [*c]usize) callconv(.c) i32 {
    const driver = Bridge.from(ctx).driver;
    const size = driver.gatt.?.read_value(driver.context, std.mem.span(characteristic), if (service != null) std.mem.span(service) else null, timeout, data[0..capacity]) catch |err| return errors.status(err);
    if (size > capacity) return c.ALLBLUE_ERR_INVALID_ARG;
    n.* = size;
    return c.ALLBLUE_OK;
}

fn mtu(ctx: ?*anyopaque, peer: u32, out: [*c]c.allblue_ble_mtu_t) callconv(.c) i32 {
    const driver = Bridge.from(ctx).driver;
    const value = driver.gatt.?.mtu(driver.context, if (peer == 0) null else peer) catch |err| return errors.status(err);
    out.* = .{ .att_mtu = value.att_mtu orelse 0, .max_write_payload = value.max_write_payload orelse 0, .peer_limit = value.peer_limit orelse 0, .effective_payload = value.effective_payload orelse 0 };
    return c.ALLBLUE_OK;
}
