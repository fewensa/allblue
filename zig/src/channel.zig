const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const Error = errors.Error;
const types = @import("types.zig");
const reports = @import("write_report.zig");
const subscriptions = @import("watch.zig");
const CustomFlowConfig = @import("flow.zig").CustomFlowConfig;

pub const DisconnectKind = enum(i32) {
    local_close = c.ALLBLUE_DISCONNECT_LOCAL_CLOSE,
    device_removed = c.ALLBLUE_DISCONNECT_DEVICE_REMOVED,
    bluetooth_link_lost = c.ALLBLUE_DISCONNECT_BLUETOOTH_LINK_LOST,
    network_lost = c.ALLBLUE_DISCONNECT_NETWORK_LOST,
    peer_closed = c.ALLBLUE_DISCONNECT_PEER_CLOSED,
    transport_error = c.ALLBLUE_DISCONNECT_TRANSPORT_ERROR,
    unknown = c.ALLBLUE_DISCONNECT_UNKNOWN,
    _,
};

pub const DisconnectReason = struct {
    kind: DisconnectKind,
    diagnostic: ?Error,
};

fn readReason(raw: *c.allblue_channel_t) Error!?DisconnectReason {
    var kind: i32 = undefined;
    try errors.check(c.allblue_channel_disconnect_reason(raw, &kind));
    if (kind == c.ALLBLUE_DISCONNECT_NONE) return null;
    const diagnostic = c.allblue_channel_disconnect_diagnostic(raw);
    return .{ .kind = @enumFromInt(kind), .diagnostic = if (errors.check(diagnostic)) null else |err| err };
}

pub const Channel = struct {
    raw: ?*c.allblue_channel_t,
    terminal: ?DisconnectReason = null,
    lock: std.Thread.RwLock = .{},
    read_timeout_ms: u32 = 2000,
    default_write_mode: types.WriteMode = .default,

    has_ble: bool = false,

    pub fn asBle(self: *Channel) ?@import("ble.zig").BleChannel {
        return if (self.has_ble) .{ .channel = self } else null;
    }

    pub fn borrow(self: *Channel) Error!*c.allblue_channel_t {
        self.lock.lockShared();
        return self.raw orelse {
            self.lock.unlockShared();
            return error.Disconnected;
        };
    }

    pub fn state(self: *Channel) types.ConnectionState {
        const raw = self.borrow() catch return .disconnected;
        defer self.lock.unlockShared();
        return @enumFromInt(c.allblue_channel_state(raw));
    }

    /// Available by the disconnected state callback and retained after close.
    pub fn disconnectReason(self: *Channel) Error!?DisconnectReason {
        self.lock.lockShared();
        defer self.lock.unlockShared();
        return if (self.raw) |raw| readReason(raw) else self.terminal;
    }

    pub fn netInfo(self: *Channel) Error!@import("net_info.zig").NetInfo {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        return @import("net_info.zig").NetInfo.read(raw);
    }

    pub fn maxPacketSize(self: *Channel) usize {
        const raw = self.borrow() catch return 0;
        defer self.lock.unlockShared();
        return c.allblue_channel_max_packet_size(raw);
    }

    pub fn write(self: *Channel, bytes: []const u8, mode: types.WriteMode) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try errors.check(c.allblue_channel_write(raw, bytes.ptr, bytes.len, @intFromEnum(mode)));
    }

    pub fn writeReport(self: *Channel, bytes: []const u8, options: reports.WriteReportOptions) Error!reports.WriteReport {
        var ticket: ?*c.allblue_prepared_write_t = null;
        {
            const raw = try self.borrow();
            defer self.lock.unlockShared();
            try errors.check(c.allblue_channel_prepare_write(raw, &ticket));
        }
        defer c.allblue_prepared_write_free(ticket);
        return reports.write(ticket.?, bytes, options);
    }

    pub fn cancelWrites(self: *Channel) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try errors.check(c.allblue_channel_cancel_writes(raw));
    }

    pub fn writeCharacteristic(self: *Channel, bytes: []const u8, uuid: ?[:0]const u8, with_response: ?bool, mode: types.WriteMode) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try errors.check(c.allblue_ble_write_characteristic(raw, if (uuid) |id| id.ptr else null, if (with_response) |response| @intFromBool(response) else -1, @intFromEnum(mode), bytes.ptr, bytes.len));
    }

    pub fn read(self: *Channel, buf: []u8, timeout_ms: u32) Error!usize {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        var n: usize = undefined;
        try errors.check(c.allblue_channel_read(raw, buf.ptr, buf.len, timeout_ms, &n));
        return n;
    }

    pub fn readExact(self: *Channel, buf: []u8, timeout_ms: u32) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try errors.check(c.allblue_channel_read_exact(raw, buf.ptr, buf.len, timeout_ms));
    }

    pub fn tryRead(self: *Channel, buf: []u8) Error!usize {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        var n: usize = undefined;
        try errors.check(c.allblue_channel_try_read(raw, buf.ptr, buf.len, &n));
        return n;
    }

    pub fn clearReadBuffer(self: *Channel) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try errors.check(c.allblue_channel_clear_read_buffer(raw));
    }

    pub fn watch(self: *Channel, ctx: anytype, comptime cb: fn (@TypeOf(ctx), []const u8) void) Error!subscriptions.WatchSubscription {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        return subscriptions.watch(self, raw, ctx, cb);
    }

    /// Receives each incoming packet separately. Copy its slices to retain them after cb returns.
    pub fn watchPackets(self: *Channel, ctx: anytype, comptime cb: fn (@TypeOf(ctx), subscriptions.Packet) void) Error!subscriptions.PacketWatcher {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        return subscriptions.watchPackets(self, raw, ctx, cb);
    }

    pub fn watchState(self: *Channel, ctx: anytype, comptime cb: fn (@TypeOf(ctx), types.ConnectionState) void) Error!subscriptions.WatchSubscription {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        return subscriptions.watchState(self, raw, ctx, cb);
    }

    pub fn setCustomFlow(self: *Channel, flow: ?*const CustomFlowConfig) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try errors.check(c.allblue_channel_set_custom_flow(raw, if (flow) |config| &config.raw else null));
    }

    /// Wake pending operations, then release the handle once they return.
    pub fn close(self: *Channel) void {
        // Close may run alongside a blocked reader. Free needs exclusive ownership.
        const raw = self.borrow() catch return;
        _ = c.allblue_channel_close(raw);
        self.lock.unlockShared();

        self.lock.lock();
        defer self.lock.unlock();
        if (self.raw) |live| {
            self.terminal = readReason(live) catch null;
            self.raw = null;
            c.allblue_channel_free(live);
        }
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
