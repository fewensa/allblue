const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");

pub const PairingKind = enum(i32) {
    request_pin = 1,
    confirm = 2,
    display_pin = 3,
};

/// Strings are valid only for the duration of the handler call.
pub const PairingPrompt = struct {
    kind: PairingKind,
    device_id: [:0]const u8,
    passkey: ?u32,
    display_pin: ?[:0]const u8,
};

pub const PairingReply = union(enum) {
    reject,
    accept,
    pin: [:0]const u8,
    cancel,
};

pub const PairingHandler = *const fn (?*anyopaque, PairingPrompt) errors.Error!PairingReply;

pub const PairingOptions = struct {
    handler: PairingHandler,
    context: ?*anyopaque = null,
    timeout_ms: u32 = 30_000,
    /// When supplied, the caller owns the control and its timeout.
    control: ?PairingControl = null,
};

/// One pairing request. Cancel may run concurrently; free after all borrowers return.
pub const PairingControl = struct {
    raw: *c.allblue_pairing_dialog_t,

    pub fn init(timeout_ms: u32) errors.Error!PairingControl {
        if (timeout_ms == 0) return error.InvalidArg;
        var raw: ?*c.allblue_pairing_dialog_t = null;
        try errors.check(c.allblue_pairing_dialog_new(timeout_ms, &raw));
        return .{ .raw = raw orelse return error.Internal };
    }

    pub fn cancel(self: PairingControl) void {
        c.allblue_pairing_dialog_cancel(self.raw);
    }

    pub fn deinit(self: PairingControl) void {
        c.allblue_pairing_dialog_free(self.raw);
    }
};

const Operation = struct {
    control: PairingControl,
    request: *const c.allblue_access_request_t,
    result: *?*c.allblue_access_result_t,
    finished: std.Thread.ResetEvent = .{},
    status: i32 = c.ALLBLUE_ERR_INTERNAL,

    fn perform(self: *Operation) void {
        self.status = c.allblue_request_access_with_pairing_dialog(self.request, self.control.raw, self.result);
        self.finished.set();
    }
};

pub fn run(options: PairingOptions, request: *const c.allblue_access_request_t, result: *?*c.allblue_access_result_t) c.allblue_status_t {
    const control = options.control orelse PairingControl.init(options.timeout_ms) catch |err| return errors.status(err);
    defer if (options.control == null) control.deinit();
    var operation: Operation = .{ .control = control, .request = request, .result = result };
    const worker = std.Thread.spawn(.{}, Operation.perform, .{&operation}) catch return c.ALLBLUE_ERR_IO;
    pump(options, &operation) catch |err| {
        control.cancel();
        worker.join();
        if (result.*) |raw| {
            c.allblue_access_result_free(raw);
            result.* = null;
        }
        return errors.status(err);
    };
    worker.join();
    return operation.status;
}

fn pump(options: PairingOptions, operation: *Operation) errors.Error!void {
    while (!operation.finished.isSet()) {
        var raw: [*c]c.allblue_pairing_prompt_t = null;
        errors.check(c.allblue_pairing_dialog_take(operation.control.raw, &raw)) catch |err| {
            if (ended(err)) return;
            return err;
        };
        if (raw != null) {
            defer c.allblue_pairing_prompt_free(raw);
            const challenge = try prompt(raw.*);
            const response = options.handler(options.context, challenge);
            if (operation.finished.isSet()) return;
            const answer = try response;
            reply(operation.control, raw.*.ticket, challenge.kind, answer) catch |err| {
                if (ended(err)) return;
                return err;
            };
        }
        operation.finished.timedWait(10 * std.time.ns_per_ms) catch {};
    }
}

fn prompt(raw: c.allblue_pairing_prompt_t) errors.Error!PairingPrompt {
    const kind = std.meta.intToEnum(PairingKind, raw.kind) catch return error.InvalidArg;
    const id = if (raw.device_id == null) return error.InvalidArg else std.mem.span(raw.device_id);
    const display = if (raw.display_pin == null) null else std.mem.span(raw.display_pin);
    if (id.len == 0 or (kind == .display_pin and (display == null or display.?.len == 0)))
        return error.InvalidArg;
    return .{
        .kind = kind,
        .device_id = id,
        .passkey = if (raw.passkey_or_minus_one < 0) null else @intCast(raw.passkey_or_minus_one),
        .display_pin = display,
    };
}

fn reply(control: PairingControl, ticket: u64, kind: PairingKind, value: PairingReply) errors.Error!void {
    const decision: i32 = switch (value) {
        .reject => 0,
        .accept => if (kind == .request_pin) return error.InvalidArg else 1,
        .pin => |pin| if (kind != .request_pin or pin.len == 0 or pin.len > 255 or
            std.mem.indexOfScalar(u8, pin, 0) != null or !std.unicode.utf8ValidateSlice(pin))
            return error.InvalidArg
        else
            2,
        .cancel => -11,
    };
    try errors.check(c.allblue_pairing_dialog_reply(control.raw, ticket, decision, if (value == .pin) value.pin.ptr else null));
}

fn ended(err: errors.Error) bool {
    return err == error.Cancelled or err == error.Timeout or err == error.NotFound;
}
