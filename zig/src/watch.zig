const c = @import("c.zig").abi;
const errors = @import("error.zig");
const ConnectionState = @import("types.zig").ConnectionState;

const Channel = @import("channel.zig").Channel;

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
