const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const WriteMode = @import("types.zig").WriteMode;

pub const WriteOutcome = enum(i32) {
    success = c.ALLBLUE_WRITE_SUCCESS,
    failure = c.ALLBLUE_WRITE_FAILURE,
    cancelled = c.ALLBLUE_WRITE_CANCELLED,
};
pub const WriteConfirmation = enum(i32) {
    driver_accepted = c.ALLBLUE_WRITE_DRIVER_ACCEPTED,
    os_accepted = c.ALLBLUE_WRITE_OS_ACCEPTED,
    peer_acknowledged = c.ALLBLUE_WRITE_PEER_ACKNOWLEDGED,
};
pub const WriteReport = struct {
    outcome: WriteOutcome,
    confirmation: WriteConfirmation,
    confirmed_bytes: usize,
    submitted_unknown_bytes: ?usize,
    unsubmitted_bytes: usize,
    observes_submission: bool,
    failure: ?errors.Error,
};
pub const WriteReportOptions = struct {
    mode: WriteMode = .default,
    on_submitted: ?*const fn (?*anyopaque) void = null,
    context: ?*anyopaque = null,

    fn submitted(ctx: ?*anyopaque) callconv(.c) void {
        const self: *const WriteReportOptions = @ptrCast(@alignCast(ctx));
        self.on_submitted.?(self.context);
    }
};
pub fn write(raw: *c.allblue_channel_t, bytes: []const u8, options: WriteReportOptions) errors.Error!WriteReport {
    var report = c.allblue_write_report_t{ .struct_size = @sizeOf(c.allblue_write_report_t) };
    try errors.check(c.allblue_channel_write_report_v2(raw, bytes.ptr, bytes.len, @intFromEnum(options.mode), if (options.on_submitted != null) WriteReportOptions.submitted else null, @constCast(&options), &report));
    return .{
        .outcome = @enumFromInt(report.outcome),
        .confirmation = @enumFromInt(report.confirmation),
        .confirmed_bytes = report.confirmed_bytes,
        .submitted_unknown_bytes = if (report.submitted_unknown_bytes == std.math.maxInt(usize)) null else report.submitted_unknown_bytes,
        .unsubmitted_bytes = report.unsubmitted_bytes,
        .observes_submission = report.observes_submission != 0,
        .failure = if (errors.check(report.status)) null else |err| err,
    };
}
