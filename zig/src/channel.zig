const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const Error = errors.Error;
const types = @import("types.zig");
const subscriptions = @import("watch.zig");
const CustomFlowConfig = @import("flow.zig").CustomFlowConfig;

pub const Channel = struct {
    raw: *c.allblue_channel_t,
    read_timeout_ms: u32 = 2000,
    default_write_mode: types.WriteMode = .default,

    pub fn state(self: *const Channel) types.ConnectionState {
        return @enumFromInt(c.allblue_channel_state(self.raw));
    }

    pub fn maxPacketSize(self: *const Channel) usize {
        return c.allblue_channel_max_packet_size(self.raw);
    }

    pub fn write(self: *Channel, bytes: []const u8, mode: types.WriteMode) Error!void {
        try errors.check(c.allblue_channel_write(self.raw, bytes.ptr, bytes.len, @intFromEnum(mode)));
    }

    pub fn read(self: *Channel, buf: []u8, timeout_ms: u32) Error!usize {
        var n: usize = undefined;
        try errors.check(c.allblue_channel_read(self.raw, buf.ptr, buf.len, timeout_ms, &n));
        return n;
    }

    pub fn readExact(self: *Channel, buf: []u8, timeout_ms: u32) Error!void {
        try errors.check(c.allblue_channel_read_exact(self.raw, buf.ptr, buf.len, timeout_ms));
    }

    pub fn tryRead(self: *Channel, buf: []u8) Error!usize {
        var n: usize = undefined;
        try errors.check(c.allblue_channel_try_read(self.raw, buf.ptr, buf.len, &n));
        return n;
    }

    pub fn clearReadBuffer(self: *Channel) Error!void {
        try errors.check(c.allblue_channel_clear_read_buffer(self.raw));
    }

    pub fn watch(self: *Channel, ctx: anytype, comptime cb: fn (@TypeOf(ctx), []const u8) void) Error!subscriptions.WatchSubscription {
        return subscriptions.watch(self.raw, ctx, cb);
    }

    pub fn watchState(self: *Channel, ctx: anytype, comptime cb: fn (@TypeOf(ctx), types.ConnectionState) void) Error!subscriptions.WatchSubscription {
        return subscriptions.watchState(self.raw, ctx, cb);
    }

    pub fn setCustomFlow(self: *Channel, flow: ?*const CustomFlowConfig) Error!void {
        try errors.check(c.allblue_channel_set_custom_flow(self.raw, if (flow) |config| &config.raw else null));
    }

    /// Cancel watches and finish concurrent operations before releasing the channel.
    pub fn close(self: *Channel) void {
        _ = c.allblue_channel_close(self.raw);
        c.allblue_channel_free(self.raw);
        self.* = undefined;
    }

    const ReaderError = Error || error{TimedOut};
    pub const Reader = std.io.GenericReader(*Channel, ReaderError, readStream);
    pub const Writer = std.io.GenericWriter(*Channel, Error, writeStream);

    fn readStream(self: *Channel, buf: []u8) ReaderError!usize {
        return self.read(buf, self.read_timeout_ms) catch |err| switch (err) {
            error.Disconnected => 0,
            error.Timeout => error.TimedOut,
            else => err,
        };
    }

    fn writeStream(self: *Channel, bytes: []const u8) Error!usize {
        try self.write(bytes, self.default_write_mode);
        return bytes.len;
    }

    pub fn reader(self: *Channel) Reader {
        return .{ .context = self };
    }

    pub fn writer(self: *Channel) Writer {
        return .{ .context = self };
    }
};
