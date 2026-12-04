const std = @import("std");
const c = @import("c.zig").abi;

const reports = @import("write_report.zig");
const open_options = @import("open_options.zig");

const cancelled_status: i32 = -11;

pub const Error = error{ InvalidArg, NotFound, Permission, Timeout, Disconnected, PacketTooBig, Unsupported, Busy, Io, Internal, Cancelled };

pub fn check(status: i32) Error!void {
    return switch (status) {
        c.ALLBLUE_HID_OK => {},
        c.ALLBLUE_HID_ERR_INVALID_ARG => error.InvalidArg,
        c.ALLBLUE_HID_ERR_NOT_FOUND => error.NotFound,
        c.ALLBLUE_HID_ERR_PERMISSION => error.Permission,
        c.ALLBLUE_HID_ERR_TIMEOUT => error.Timeout,
        c.ALLBLUE_HID_ERR_DISCONNECTED => error.Disconnected,
        c.ALLBLUE_HID_ERR_PACKET_TOO_BIG => error.PacketTooBig,
        c.ALLBLUE_HID_ERR_UNSUPPORTED => error.Unsupported,
        c.ALLBLUE_HID_ERR_BUSY => error.Busy,
        c.ALLBLUE_HID_ERR_IO => error.Io,
        c.ALLBLUE_HID_ERR_INTERNAL => error.Internal,
        cancelled_status => error.Cancelled,
        else => error.Internal,
    };
}

/// Borrowed until the next native call on this thread.
pub fn lastErrorMessage() []const u8 {
    const message = c.allblue_hid_last_error_message();
    return if (message == null) "" else std.mem.span(message);
}

const Allocator = std.mem.Allocator;

pub const ALLBlueHidInfo = struct {
    id: [:0]const u8,
    path: ?[:0]const u8,
    serial_number: ?[:0]const u8,
    manufacturer: ?[:0]const u8,
    product: ?[:0]const u8,
    vid: u16,
    pid: u16,
    release_number: u16,
    usage_page: u16,
    usage: u16,
    bus_type: i32,
    max_input_report_len: usize,
    max_output_report_len: usize,
    max_feature_report_len: usize,

    fn borrowed(raw: *const c.allblue_hid_info_t) ALLBlueHidInfo {
        return .{
            .id = std.mem.span(raw.id),
            .path = if (raw.path == null) null else std.mem.span(raw.path),
            .serial_number = if (raw.serial_number == null) null else std.mem.span(raw.serial_number),
            .manufacturer = if (raw.manufacturer == null) null else std.mem.span(raw.manufacturer),
            .product = if (raw.product == null) null else std.mem.span(raw.product),
            .vid = raw.vid,
            .pid = raw.pid,
            .release_number = raw.release_number,
            .usage_page = raw.usage_page,
            .usage = raw.usage,
            .bus_type = raw.bus_type,
            .max_input_report_len = raw.max_input_report_len,
            .max_output_report_len = raw.max_output_report_len,
            .max_feature_report_len = raw.max_feature_report_len,
        };
    }

    pub fn clone(self: ALLBlueHidInfo, a: Allocator) Allocator.Error!ALLBlueHidInfo {
        var copy = self;
        copy.id = try a.dupeZ(u8, self.id);
        errdefer a.free(copy.id);
        copy.path = if (self.path) |s| try a.dupeZ(u8, s) else null;
        errdefer if (copy.path) |s| a.free(s);
        copy.serial_number = if (self.serial_number) |s| try a.dupeZ(u8, s) else null;
        errdefer if (copy.serial_number) |s| a.free(s);
        copy.manufacturer = if (self.manufacturer) |s| try a.dupeZ(u8, s) else null;
        errdefer if (copy.manufacturer) |s| a.free(s);
        copy.product = if (self.product) |s| try a.dupeZ(u8, s) else null;
        return copy;
    }

    pub fn deinit(self: ALLBlueHidInfo, a: Allocator) void {
        a.free(self.id);
        if (self.path) |s| a.free(s);
        if (self.serial_number) |s| a.free(s);
        if (self.manufacturer) |s| a.free(s);
        if (self.product) |s| a.free(s);
    }
};

pub const DiscoverSubscription = struct {
    raw: ?*c.allblue_hid_discoverer_t,

    /// Reports a terminal provider failure. Call before cancellation on the subscription's owner.
    pub fn checkStatus(self: DiscoverSubscription) Error!void {
        const handle = self.raw orelse return error.Cancelled;
        try check(c.allblue_hid_discover_status(handle));
    }

    pub fn cancel(self: *DiscoverSubscription) void {
        const handle = self.raw orelse return;
        self.raw = null;
        c.allblue_hid_discover_stop(handle);
    }
};

pub const HidWatchSubscription = struct {
    device: ?*ALLBlueHidDevice,
    id: u64,
    pub fn cancel(self: *HidWatchSubscription) void {
        const device = self.device orelse return;
        self.device = null;
        const raw = device.borrow() catch return;
        defer device.lock.unlockShared();
        _ = c.allblue_hid_unwatch(raw, self.id);
    }
};

const Filter = *const fn (ALLBlueHidInfo) bool;
fn filterInfo(raw: [*c]const c.allblue_hid_info_t, user: ?*anyopaque) callconv(.c) u8 {
    const predicate: *const Filter = @ptrCast(@alignCast(user));
    return @intFromBool(predicate.*(ALLBlueHidInfo.borrowed(@ptrCast(raw))));
}

pub const InputReport = struct { report_id: u8, len: usize };

pub const ALLBlueHidDevice = struct {
    pub const isDiscovering = @import("discovery_state.zig").isDiscovering;
    pub const watchDiscoveryState = @import("discovery_state.zig").watchDiscoveryState;

    raw: ?*c.allblue_hid_device_t,
    lock: std.Thread.RwLock = .{},

    fn borrow(self: *ALLBlueHidDevice) Error!*c.allblue_hid_device_t {
        self.lock.lockShared();
        return self.raw orelse {
            self.lock.unlockShared();
            return error.Disconnected;
        };
    }

    pub fn devices(a: Allocator, filter: ?Filter) (Allocator.Error || Error)![]ALLBlueHidInfo {
        var raw: [*c]c.allblue_hid_info_t = null;
        var count: usize = 0;
        var predicate = filter;
        try check(c.allblue_hid_devices(if (filter != null) filterInfo else null, if (predicate) |*p| @ptrCast(p) else null, &raw, &count));
        defer c.allblue_hid_devices_free(raw, count);
        if (count == 0) return a.alloc(ALLBlueHidInfo, 0);
        const list = try a.alloc(ALLBlueHidInfo, count);
        errdefer a.free(list);
        var completed: usize = 0;
        errdefer for (list[0..completed]) |d| d.deinit(a);
        for (list, 0..) |*dst, i| {
            dst.* = try ALLBlueHidInfo.borrowed(@ptrCast(&raw[i])).clone(a);
            completed += 1;
        }
        return list;
    }

    pub fn freeDevices(a: Allocator, list: []ALLBlueHidInfo) void {
        for (list) |d| d.deinit(a);
        a.free(list);
    }

    pub fn discover(ctx: anytype, comptime filter: ?fn (@TypeOf(ctx), ALLBlueHidInfo) bool, comptime on_device: fn (@TypeOf(ctx), ALLBlueHidInfo) void) Error!DiscoverSubscription {
        const Callback = struct {
            fn accept(raw: [*c]const c.allblue_hid_info_t, user: ?*anyopaque) callconv(.c) u8 {
                return @intFromBool(filter.?(@ptrCast(@alignCast(user)), ALLBlueHidInfo.borrowed(@ptrCast(raw))));
            }
            fn found(raw: [*c]const c.allblue_hid_info_t, user: ?*anyopaque) callconv(.c) void {
                on_device(@ptrCast(@alignCast(user)), ALLBlueHidInfo.borrowed(@ptrCast(raw)));
            }
        };
        var handle: ?*c.allblue_hid_discoverer_t = null;
        try check(c.allblue_hid_discover(if (filter != null) Callback.accept else null, Callback.found, @constCast(ctx), &handle));
        return .{ .raw = handle };
    }

    pub fn open(info: ALLBlueHidInfo) Error!ALLBlueHidDevice {
        var handle: ?*c.allblue_hid_device_t = null;
        try check(c.allblue_hid_open(info.id.ptr, &handle));
        return .{ .raw = handle.? };
    }

    pub fn openWithRetry(info: ALLBlueHidInfo, retry: open_options.OpenRetry) Error!ALLBlueHidDevice {
        const control = try open_options.OpenControl.init(retry);
        defer control.deinit();
        return openWithControl(info, control);
    }

    pub fn openWithControl(info: ALLBlueHidInfo, control: open_options.OpenControl) Error!ALLBlueHidDevice {
        if (std.mem.indexOfScalar(u8, info.id, 0) != null) return error.InvalidArg;
        var handle: ?*c.allblue_hid_device_t = null;
        try check(c.allblue_hid_open_with_control(info.id.ptr, control.raw, &handle));
        return .{ .raw = handle.? };
    }

    pub fn writeOutputReport(self: *ALLBlueHidDevice, report_id: u8, bytes: []const u8) Error!usize {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        var n: usize = undefined;
        try check(c.allblue_hid_write_output_report(raw, report_id, bytes.ptr, bytes.len, &n));
        return n;
    }

    /// Send one discrete output report. Counts exclude the report ID and any platform padding.
    pub fn writeReport(self: *ALLBlueHidDevice, report_id: u8, payload: []const u8, options: reports.WriteReportOptions) Error!reports.WriteReport {
        var ticket: ?*c.allblue_hid_prepared_write_t = null;
        {
            const raw = try self.borrow();
            defer self.lock.unlockShared();
            try check(c.allblue_hid_prepare_output_write(raw, &ticket));
        }
        defer c.allblue_hid_prepared_write_free(ticket);
        return reports.execute(ticket.?, report_id, payload, options);
    }

    pub fn cancelWrites(self: *ALLBlueHidDevice) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try check(c.allblue_hid_cancel_writes(raw));
    }

    pub fn clearReadBuffer(self: *ALLBlueHidDevice) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try check(c.allblue_hid_clear_read_buffer(raw));
    }

    pub fn readInputReport(self: *ALLBlueHidDevice, buf: []u8, timeout_ms: i64) Error!InputReport {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        var report: InputReport = undefined;
        try check(c.allblue_hid_read_input_report(raw, &report.report_id, buf.ptr, buf.len, timeout_ms, &report.len));
        return report;
    }

    pub fn sendFeatureReport(self: *ALLBlueHidDevice, report_id: u8, bytes: []const u8) Error!void {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        try check(c.allblue_hid_send_feature_report(raw, report_id, bytes.ptr, bytes.len));
    }

    pub fn getFeatureReport(self: *ALLBlueHidDevice, report_id: u8, buf: []u8) Error!usize {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        var n: usize = undefined;
        try check(c.allblue_hid_get_feature_report(raw, report_id, buf.ptr, buf.len, &n));
        return n;
    }

    pub fn watchInputReports(self: *ALLBlueHidDevice, ctx: anytype, comptime cb: fn (@TypeOf(ctx), u8, []const u8) void) Error!HidWatchSubscription {
        const raw = try self.borrow();
        defer self.lock.unlockShared();
        const Callback = struct {
            fn call(id: u8, bytes: [*c]const u8, len: usize, user: ?*anyopaque) callconv(.c) void {
                cb(@ptrCast(@alignCast(user)), id, bytes[0..len]);
            }
        };
        var id: u64 = undefined;
        try check(c.allblue_hid_watch_input_reports(raw, Callback.call, @constCast(ctx), &id));
        return .{ .device = self, .id = id };
    }

    pub fn close(self: *ALLBlueHidDevice) void {
        // Close may run alongside a blocked reader. Free needs exclusive ownership.
        const raw = self.borrow() catch return;
        _ = c.allblue_hid_close(raw);
        self.lock.unlockShared();

        self.lock.lock();
        defer self.lock.unlock();
        if (self.raw) |live| {
            self.raw = null;
            c.allblue_hid_free(live);
        }
    }
};
