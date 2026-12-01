const c = @import("c.zig").abi;
const errors = @import("error.zig");
const ConnectionState = @import("types.zig").ConnectionState;

pub const WatchSubscription = struct {
    channel: ?*c.allblue_channel_t,
    id: u64,

    pub fn cancel(self: *WatchSubscription) void {
        const channel = self.channel orelse return;
        self.channel = null;
        _ = c.allblue_channel_unwatch(channel, self.id);
    }
};

pub fn watch(channel: *c.allblue_channel_t, ctx: anytype, comptime cb: fn (@TypeOf(ctx), []const u8) void) errors.Error!WatchSubscription {
    const Callback = struct {
        fn call(bytes: [*c]const u8, len: usize, user: ?*anyopaque) callconv(.c) void {
            cb(@ptrCast(@alignCast(user)), bytes[0..len]);
        }
    };
    var id: u64 = undefined;
    try errors.check(c.allblue_channel_watch(channel, Callback.call, @constCast(ctx), &id));
    return .{ .channel = channel, .id = id };
}

pub fn watchState(channel: *c.allblue_channel_t, ctx: anytype, comptime cb: fn (@TypeOf(ctx), ConnectionState) void) errors.Error!WatchSubscription {
    const Callback = struct {
        fn call(state: i32, user: ?*anyopaque) callconv(.c) void {
            cb(@ptrCast(@alignCast(user)), @enumFromInt(state));
        }
    };
    var id: u64 = undefined;
    try errors.check(c.allblue_channel_watch_state(channel, Callback.call, @constCast(ctx), &id));
    return .{ .channel = channel, .id = id };
}
