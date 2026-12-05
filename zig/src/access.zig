const std = @import("std");
const builtin = @import("builtin");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const pairing = @import("pairing.zig");
const endpoint = @import("endpoint.zig");
const OpenControl = @import("open_options.zig").OpenControl;
const Transport = @import("types.zig").Transport;
const Allocator = std.mem.Allocator;

pub const AccessStatus = enum(i32) {
    ready = 0,
    permission_needed = 1,
    selection_needed = 2,
    pairing_needed = 3,
    powered_off = 4,
    denied = 5,
    unsupported = 6,
    requires_operation = 7,
    unknown = 8,
    cancelled = 9,
    timeout = 10,
    missing_configuration = 11,
    unavailable = 12,
    _,
};

pub const AccessRequest = union(enum) {
    discover: Transport,
    local_network,
    open: endpoint.Endpoint,
    select: endpoint.Endpoint,
    pair: endpoint.ClassicEndpoint,
};

pub const AccessOptions = struct {
    allocator: Allocator = std.heap.page_allocator,
    control: ?OpenControl = null,
    pairing: ?pairing.PairingOptions = null,
};

pub const AccessResult = struct {
    status: AccessStatus,
    /// Resolved identity strings are valid through deinit. Other input options
    /// retain the caller-owned lifetime of the endpoint template.
    endpoint: ?endpoint.Endpoint = null,
    identity: ?[:0]const u8 = null,
    mfi_protocol: ?[:0]const u8 = null,
    message: ?[:0]const u8 = null,
    descriptor: ?i32 = null,
    allocator: Allocator,

    pub fn deinit(self: AccessResult) void {
        if (self.identity) |value| self.allocator.free(value);
        if (self.mfi_protocol) |value| self.allocator.free(value);
        if (self.message) |value| self.allocator.free(value);
        if (builtin.os.tag == .linux) {
            if (self.descriptor) |fd| std.posix.close(fd);
        }
    }

    fn copyString(self: AccessResult, value: [*c]const u8) Allocator.Error!?[:0]const u8 {
        if (value == null) return null;
        return try self.allocator.dupeZ(u8, std.mem.span(value));
    }

    fn resolve(self: *AccessResult, original: endpoint.Endpoint, raw: *const anyopaque) AccessError!void {
        var target = original;
        switch (target) {
            .ble => |*ep| {
                const opts: *const c.allblue_ble_open_opts_t = @ptrCast(@alignCast(raw));
                self.identity = try self.copyString(opts.device_id);
                ep.device_id = self.identity orelse "";
            },
            .classic => |*ep| {
                const opts: *const c.allblue_classic_open_opts_t = @ptrCast(@alignCast(raw));
                self.identity = try self.copyString(opts.device_id);
                self.mfi_protocol = try self.copyString(opts.mfi_protocol);
                ep.device_id = self.identity orelse "";
                ep.mfi_protocol = self.mfi_protocol;
            },
            .usb => |*ep| {
                const opts: *const c.allblue_usb_open_opts_t = @ptrCast(@alignCast(raw));
                self.identity = try self.copyString(opts.device_id);
                ep.device_id = self.identity;
                self.descriptor = try duplicateDescriptor(opts.android_fd);
                ep.android_fd = self.descriptor orelse -1;
            },
            .serial => |*ep| {
                const opts: *const c.allblue_serial_open_opts_t = @ptrCast(@alignCast(raw));
                self.identity = try self.copyString(opts.path);
                ep.path = self.identity orelse "";
                self.descriptor = try duplicateDescriptor(opts.android_fd);
                ep.android_fd = self.descriptor orelse -1;
            },
            else => {},
        }
        self.endpoint = target;
    }
};

fn duplicateDescriptor(native: i32) errors.Error!?i32 {
    if (native < 0) return null;
    if (builtin.os.tag == .linux) {
        const duplicate_close_on_exec = 1030; // Linux F_DUPFD_CLOEXEC.
        return @intCast(std.posix.fcntl(native, duplicate_close_on_exec, 0) catch return error.Io);
    }
    return error.Unsupported;
}

const AccessError = Allocator.Error || errors.Error;

const Call = struct {
    request: c.allblue_access_request_t,
    interactive: bool,
    pairing_options: ?pairing.PairingOptions,
    kind: *i32,
    result: *?*c.allblue_access_result_t,

    pub fn call(self: Call, kind: i32, typed: ?*const anyopaque) c.allblue_status_t {
        const input: c.allblue_endpoint_t = .{ .struct_size = @sizeOf(c.allblue_endpoint_t), .kind = kind, .options = typed };
        var request = self.request;
        request.endpoint = if (typed == null) null else &input;
        self.kind.* = kind;
        if (self.pairing_options) |opts| return pairing.run(opts, &request, self.result);
        return if (self.interactive)
            c.allblue_request_access(&request, self.result)
        else
            c.allblue_access_status(&request, self.result);
    }
};

fn evaluate(request: AccessRequest, options: AccessOptions, interactive: bool) AccessError!AccessResult {
    const managed = if (interactive) options.pairing else null;
    if (managed != null and (request != .pair or options.control != null)) return error.InvalidArg;
    var raw: ?*c.allblue_access_result_t = null;
    var kind: i32 = 0;
    const target: ?endpoint.Endpoint = switch (request) {
        .discover, .local_network => null,
        .open, .select => |ep| ep,
        .pair => |ep| .{ .classic = ep },
    };
    var raw_request = std.mem.zeroes(c.allblue_access_request_t);
    raw_request.struct_size = @sizeOf(c.allblue_access_request_t);
    raw_request.operation = switch (request) {
        .discover => 1,
        .open => 2,
        .select => 3,
        .pair => 4,
        .local_network => c.ALLBLUE_ACCESS_LOCAL_NETWORK,
    };
    raw_request.transport = if (request == .discover) @intFromEnum(request.discover) else 0;
    raw_request.control = if (options.control) |control| control.raw else null;
    const call: Call = .{
        .request = raw_request,
        .interactive = interactive,
        .pairing_options = managed,
        .kind = &kind,
        .result = &raw,
    };
    const status = if (target) |ep| switch (ep) {
        .ble => |e| call.call(1, &e.toNative()),
        .classic => |e| call.call(2, &e.toNative()),
        .usb => |e| call.call(3, &e.toNative()),
        .serial => |e| call.call(4, &e.toNative()),
        .tcp => |e| e.withNative(call),
        .udp => |e| e.withNative(call),
        .custom => return .{ .status = .unsupported, .allocator = options.allocator },
    } else call.call(0, null);
    if (managed != null and status == c.ALLBLUE_ERR_UNSUPPORTED)
        return .{ .status = .unsupported, .allocator = options.allocator };
    try errors.check(status);
    const handle = raw orelse return error.Internal;
    defer c.allblue_access_result_free(handle);

    var result: AccessResult = .{ .status = @enumFromInt(c.allblue_access_result_status(handle)), .allocator = options.allocator };
    errdefer result.deinit();
    result.message = try result.copyString(c.allblue_access_result_message(handle));
    if (result.status == .ready) {
        const prepared = c.allblue_access_result_endpoint(handle);
        if (prepared != null) {
            if (prepared.*.kind != kind) return error.Internal;
            try result.resolve(target orelse return error.Internal, prepared.*.options orelse return error.Internal);
        }
    }
    return result;
}

pub fn accessStatus(request: AccessRequest) AccessError!AccessResult {
    return accessStatusWithOptions(request, .{});
}

pub fn accessStatusWithOptions(request: AccessRequest, options: AccessOptions) AccessError!AccessResult {
    return evaluate(request, options, false);
}

pub fn requestAccess(request: AccessRequest) AccessError!AccessResult {
    return requestAccessWithOptions(request, .{});
}

pub fn requestAccessWithOptions(request: AccessRequest, options: AccessOptions) AccessError!AccessResult {
    return evaluate(request, options, true);
}
