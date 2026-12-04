const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const Error = errors.Error;
const WriteMode = @import("types.zig").WriteMode;
const WriteConfirmation = @import("write_report.zig").WriteConfirmation;
const DisconnectKind = @import("channel.zig").DisconnectKind;
const heap = std.heap.c_allocator;

pub const Ownership = enum(i32) { borrowed, transferred };
pub const Framing = enum(i32) { stream, datagram };

/// A callback borrows the sink. Retain a reference for asynchronous producers
/// and release it after their last possible event. Detached sinks ignore events.
pub const Sink = struct {
    raw: *c.allblue_custom_sink_t,
    refs: std.atomic.Value(usize) = .init(1),
    active: std.atomic.Value(bool) = .init(true),

    pub fn retain(self: *Sink) *Sink {
        _ = self.refs.fetchAdd(1, .monotonic);
        return self;
    }

    pub fn release(self: *Sink) void {
        if (self.refs.fetchSub(1, .acq_rel) == 1) {
            c.allblue_custom_sink_free(self.raw);
            heap.destroy(self);
        }
    }

    pub fn pushData(self: *Sink, bytes: []const u8) void {
        if (self.active.load(.acquire)) c.allblue_custom_sink_push_data(self.raw, bytes.ptr, bytes.len);
    }

    pub fn pushFlowControl(self: *Sink, bytes: []const u8) void {
        if (self.active.load(.acquire)) c.allblue_custom_sink_push_flow_control(self.raw, bytes.ptr, bytes.len);
    }

    pub fn notifyWriteReady(self: *Sink) void {
        if (self.active.load(.acquire)) c.allblue_custom_sink_notify_write_ready(self.raw);
    }

    pub fn disconnect(self: *Sink, kind: DisconnectKind) Error!void {
        if (self.active.load(.acquire)) try errors.check(c.allblue_custom_sink_disconnect(self.raw, @intFromEnum(kind)));
    }
};

/// Borrowed only for the duration of a driver's writePacket callback.
pub const WriteContext = struct {
    raw: *const c.allblue_custom_write_t,
    pub fn isCancelled(self: WriteContext) bool {
        return self.raw.is_cancelled.?(self.raw.context) != 0;
    }
    pub fn submitted(self: WriteContext) void {
        if (self.raw.submitted) |notify| notify(self.raw.context);
    }
};
pub const PacketResult = struct {
    confirmed_bytes: usize,
    failure: ?Error = null,
    delivery_unknown: bool = false,
};

pub const Driver = struct {
    gatt: ?@import("custom_gatt.zig").Driver = null,
    context: *anyopaque,
    attach: *const fn (*anyopaque, *Sink) Error!void,
    detach: *const fn (*anyopaque, *Sink) void,
    max_packet_size: *const fn (*anyopaque) usize,
    is_write_ready: ?*const fn (*anyopaque) bool = null,
    write_packet: *const fn (*anyopaque, []const u8, WriteContext) PacketResult,
    close: ?*const fn (*anyopaque) Error!void = null,
    framing: Framing = .stream,
    confirmation: WriteConfirmation = .driver_accepted,
    observes_submission: bool = false,
};

pub const Endpoint = struct {
    open_options: @import("open_options.zig").OpenOptions = .{},
    driver: Driver,
    ownership: Ownership = .borrowed,
    ring_capacity: usize = 0,
    write_mode: WriteMode = .default,

    pub fn open(self: Endpoint, out: *?*c.allblue_channel_t) i32 {
        const opts = self.open_options;
        if (opts.retry != null and opts.control != null) return c.ALLBLUE_ERR_INVALID_ARG;
        var owned: ?*c.allblue_open_control_t = null;
        if (opts.control == null) {
            const status = @import("open_options.zig").createControl(opts.retry, &owned);
            if (status != c.ALLBLUE_OK) return status;
        }
        defer if (owned) |raw| c.allblue_open_control_free(raw);
        const control = if (opts.control) |borrowed| borrowed.raw else owned.?;
        var remaining: u32 = undefined;
        const before = c.allblue_open_control_remaining(control, &remaining);
        if (before != c.ALLBLUE_OK) return before;
        const status = self.attach(out);
        if (status != c.ALLBLUE_OK) return status;
        const after = c.allblue_open_control_remaining(control, &remaining);
        if (after != c.ALLBLUE_OK) {
            c.allblue_channel_free(out.*);
            out.* = null;
        }
        return after;
    }

    fn attach(self: Endpoint, out: *?*c.allblue_channel_t) i32 {
        const bridge = heap.create(Bridge) catch return c.ALLBLUE_ERR_INTERNAL;
        bridge.* = .{ .driver = self.driver };
        defer bridge.release();
        const gatt = if (self.driver.gatt) |provider| @import("custom_gatt.zig").table(provider.observes_mtu) else null;
        const table = c.allblue_custom_driver_v2_t{
            .gatt = if (gatt) |*hooks| hooks else null,
            .struct_size = @sizeOf(c.allblue_custom_driver_v2_t),
            .driver_ctx = bridge,
            .framing = @intFromEnum(self.driver.framing),
            .confirmation = @intFromEnum(self.driver.confirmation),
            .observes_submission = @intFromBool(self.driver.observes_submission),
            .attach = Bridge.attach,
            .detach = Bridge.detach,
            .max_packet_size = Bridge.maxPacketSize,
            .is_write_ready = Bridge.ready,
            .write_packet = Bridge.writePacket,
            .close = if (self.driver.close != null) Bridge.close else null,
            .destroy = Bridge.destroy,
        };
        const status = c.allblue_open_custom_v2(&table, @intFromEnum(self.ownership), self.ring_capacity, @intFromEnum(self.write_mode), out);
        if (status != c.ALLBLUE_OK) bridge.releaseNative();
        return status;
    }
};

pub const Bridge = struct {
    driver: Driver,
    sink: ?*Sink = null,
    // The opening call and native vtable each hold a reference. Native ownership
    // can end during partial attach, before the opening call returns an error.
    refs: std.atomic.Value(usize) = .init(2),
    native_reference: std.atomic.Value(bool) = .init(true),

    pub fn from(ctx: ?*anyopaque) *Bridge {
        return @ptrCast(@alignCast(ctx));
    }

    fn release(self: *Bridge) void {
        if (self.refs.fetchSub(1, .acq_rel) == 1) heap.destroy(self);
    }
    fn releaseNative(self: *Bridge) void {
        if (self.native_reference.swap(false, .acq_rel)) self.release();
    }

    fn attach(ctx: ?*anyopaque, raw: [*c]c.allblue_custom_sink_t) callconv(.c) i32 {
        const self = from(ctx);
        const sink = heap.create(Sink) catch return c.ALLBLUE_ERR_INTERNAL;
        sink.* = .{ .raw = @ptrCast(raw) };
        self.sink = sink;
        self.driver.attach(self.driver.context, sink) catch |err| return errors.status(err);
        return c.ALLBLUE_OK;
    }

    fn detach(ctx: ?*anyopaque, raw: [*c]c.allblue_custom_sink_t) callconv(.c) void {
        const self = from(ctx);
        const sink = self.sink orelse {
            c.allblue_custom_sink_free(raw);
            return;
        };
        sink.active.store(false, .release);
        self.driver.detach(self.driver.context, sink);
        self.sink = null;
        sink.release();
    }

    fn maxPacketSize(ctx: ?*anyopaque) callconv(.c) usize {
        const d = from(ctx).driver;
        return d.max_packet_size(d.context);
    }
    fn ready(ctx: ?*anyopaque) callconv(.c) u8 {
        const d = from(ctx).driver;
        return if (d.is_write_ready) |check| @intFromBool(check(d.context)) else 1;
    }
    fn writePacket(ctx: ?*anyopaque, bytes: [*c]const u8, len: usize, request: [*c]const c.allblue_custom_write_t, confirmed: [*c]usize, uncertain: [*c]u8) callconv(.c) i32 {
        const d = from(ctx).driver;
        const result = d.write_packet(d.context, bytes[0..len], .{ .raw = @ptrCast(request) });
        if (result.confirmed_bytes > len) return c.ALLBLUE_ERR_INVALID_ARG;
        confirmed.* = result.confirmed_bytes;
        uncertain.* = @intFromBool(result.delivery_unknown);
        return if (result.failure) |err| errors.status(err) else c.ALLBLUE_OK;
    }
    fn close(ctx: ?*anyopaque) callconv(.c) i32 {
        const d = from(ctx).driver;
        d.close.?(d.context) catch |err| return errors.status(err);
        return c.ALLBLUE_OK;
    }
    fn destroy(ctx: ?*anyopaque) callconv(.c) void {
        from(ctx).releaseNative();
    }
};
