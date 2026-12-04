const c = @import("c.zig").abi;
const errors = @import("error.zig");

/// Total budget for open preparation, attempts and delays, in milliseconds.
pub const OpenRetry = struct {
    max_attempts: u32,
    delay_ms: u32,
    timeout_ms: u32,
};

pub const OpenOptions = struct {
    interactive: bool = false,
    retry: ?OpenRetry = null,
    /// Borrow an existing one-operation control to allow cancellation from another thread.
    control: ?OpenControl = null,

    pub fn open(self: OpenOptions, kind: i32, typed: *const anyopaque, out: *?*c.allblue_channel_t) c.allblue_status_t {
        var owned: ?*c.allblue_open_control_t = null;
        if (self.retry != null) {
            if (self.control != null) return c.ALLBLUE_ERR_INVALID_ARG;
            const status = createControl(self.retry, &owned);
            if (status != c.ALLBLUE_OK) return status;
        }
        defer if (owned) |raw| c.allblue_open_control_free(raw);
        const endpoint: c.allblue_endpoint_t = .{ .struct_size = @sizeOf(c.allblue_endpoint_t), .kind = kind, .options = typed };
        const options: c.allblue_open_options_t = .{
            .struct_size = @sizeOf(c.allblue_open_options_t),
            .interactive = @intFromBool(self.interactive),
            .control = if (self.control) |control| control.raw else owned,
        };
        return c.allblue_open_with_options(&endpoint, &options, out);
    }
};

pub const OpenControl = struct {
    raw: *c.allblue_open_control_t,

    pub fn init(retry: ?OpenRetry) errors.Error!OpenControl {
        var raw: ?*c.allblue_open_control_t = null;
        try errors.check(createControl(retry, &raw));
        return .{ .raw = raw.? };
    }

    pub fn cancel(self: OpenControl) void {
        c.allblue_open_control_cancel(self.raw);
    }

    /// Release after open and cancel calls return.
    pub fn deinit(self: OpenControl) void {
        c.allblue_open_control_free(self.raw);
    }
};

pub fn createControl(retry: ?OpenRetry, out: *?*c.allblue_open_control_t) c.allblue_status_t {
    const options: ?c.allblue_open_retry_t = if (retry) |r| .{
        .struct_size = @sizeOf(c.allblue_open_retry_t),
        .max_attempts = r.max_attempts,
        .delay_ms = r.delay_ms,
        .timeout_ms = r.timeout_ms,
    } else null;
    return c.allblue_open_control_new(if (options) |*o| o else null, out);
}
