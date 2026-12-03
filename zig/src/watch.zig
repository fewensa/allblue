const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const ConnectionState = @import("types.zig").ConnectionState;

const Channel = @import("channel.zig").Channel;

/// All slices are borrowed until the packet callback returns.
pub const Packet = struct {
    data: []const u8,
    kind: @import("types.zig").PacketKind = .data,
    remote_ip: ?[:0]const u8 = null,
    remote_port: ?u16 = null,
    source: ?[:0]const u8 = null,
    service_uuid: ?[:0]const u8,
    characteristic_uuid: ?[:0]const u8,
};

pub const PacketWatcher = WatchSubscription;

pub const WatchSubscription = struct {
    channel: ?*Channel,
    id: u64,

    pub fn cancel(self: *WatchSubscription) void {
        const channel = self.channel orelse return;
        self.channel = null;
        channel.lock.lockShared();
        defer channel.lock.unlockShared();
        const raw = channel.raw orelse return;
        _ = c.allblue_channel_unwatch(raw, self.id);
    }
};

pub fn watch(owner: *Channel, channel: *c.allblue_channel_t, ctx: anytype, comptime cb: fn (@TypeOf(ctx), []const u8) void) errors.Error!WatchSubscription {
    const Callback = struct {
        fn call(bytes: [*c]const u8, len: usize, user: ?*anyopaque) callconv(.c) void {
            cb(@ptrCast(@alignCast(user)), bytes[0..len]);
        }
    };
    var id: u64 = undefined;
    try errors.check(c.allblue_channel_watch(channel, Callback.call, @constCast(ctx), &id));
    return .{ .channel = owner, .id = id };
}

pub fn watchPackets(owner: *Channel, channel: *c.allblue_channel_t, ctx: anytype, comptime cb: fn (@TypeOf(ctx), Packet) void) errors.Error!PacketWatcher {
    const Callback = struct {
        fn call(p: [*c]const c.allblue_packet_detail_t, user: ?*anyopaque) callconv(.c) void {
            cb(@ptrCast(@alignCast(user)), .{
                .data = if (p.*.length == 0) &.{} else p.*.data[0..p.*.length],
                .kind = @enumFromInt(p.*.kind),
                .remote_ip = @import("net.zig").string(p.*.remote_ip),
                .remote_port = if (p.*.remote_ip != null) p.*.remote_port else null,
                .source = @import("net.zig").string(p.*.source),
                .service_uuid = @import("net.zig").string(p.*.service_uuid),
                .characteristic_uuid = @import("net.zig").string(p.*.characteristic_uuid),
            });
        }
    };
    var id: u64 = undefined;
    try errors.check(c.allblue_channel_watch_packet_details(channel, Callback.call, @constCast(ctx), &id));
    return .{ .channel = owner, .id = id };
}

pub fn watchState(owner: *Channel, channel: *c.allblue_channel_t, ctx: anytype, comptime cb: fn (@TypeOf(ctx), ConnectionState) void) errors.Error!WatchSubscription {
    const Callback = struct {
        fn call(state: i32, user: ?*anyopaque) callconv(.c) void {
            cb(@ptrCast(@alignCast(user)), @enumFromInt(state));
        }
    };
    var id: u64 = undefined;
    try errors.check(c.allblue_channel_watch_state(channel, Callback.call, @constCast(ctx), &id));
    return .{ .channel = owner, .id = id };
}
