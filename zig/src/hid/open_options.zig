const c = @import("c.zig").abi;
const device = @import("device.zig");

/// Total deadline for lookup, attempts and retry delays, in milliseconds.
pub const OpenRetry = struct {
    max_attempts: u32,
    delay_ms: u32,
    timeout_ms: u32,
};

pub const OpenControl = struct {
    raw: *c.allblue_hid_open_control_t,

    pub fn init(retry: ?OpenRetry) device.Error!OpenControl {
        const options: ?c.allblue_hid_open_retry_t = if (retry) |r| .{
            .struct_size = @sizeOf(c.allblue_hid_open_retry_t),
            .max_attempts = r.max_attempts,
            .delay_ms = r.delay_ms,
            .timeout_ms = r.timeout_ms,
        } else null;
        var raw: ?*c.allblue_hid_open_control_t = null;
        try device.check(c.allblue_hid_open_control_new(if (options) |*o| o else null, &raw));
        return .{ .raw = raw.? };
    }

    pub fn cancel(self: OpenControl) void {
        c.allblue_hid_open_control_cancel(self.raw);
    }

    /// Release after open and cancel calls return.
    pub fn deinit(self: OpenControl) void {
        c.allblue_hid_open_control_free(self.raw);
    }
};
