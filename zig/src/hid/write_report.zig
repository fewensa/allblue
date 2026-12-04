const std = @import("std");
const c = @import("c.zig").abi;
const device = @import("device.zig");

pub const WriteOutcome = enum(i32) {
    success = c.ALLBLUE_HID_WRITE_SUCCESS,
    failure = c.ALLBLUE_HID_WRITE_FAILURE,
    cancelled = c.ALLBLUE_HID_WRITE_CANCELLED,
};
pub const WriteConfirmation = enum(i32) {
    driver_accepted = c.ALLBLUE_HID_WRITE_DRIVER_ACCEPTED,
    os_accepted = c.ALLBLUE_HID_WRITE_OS_ACCEPTED,
};
pub const WriteReport = struct {
    outcome: WriteOutcome,
    confirmation: WriteConfirmation,
    confirmed_bytes: usize,
    submitted_unknown_bytes: ?usize,
    unsubmitted_bytes: usize,
    observes_submission: bool,
    failure: ?device.Error,
};

pub const WriteReportOptions = struct {
    on_submitted: ?*const fn (?*anyopaque) void = null,
    context: ?*anyopaque = null,

    fn submitted(ctx: ?*anyopaque) callconv(.c) void {
        const opts: *const WriteReportOptions = @ptrCast(@alignCast(ctx));
        opts.on_submitted.?(opts.context);
    }
};

pub fn execute(ticket: *c.allblue_hid_prepared_write_t, id: u8, payload: []const u8, options: WriteReportOptions) device.Error!WriteReport {
    var report = c.allblue_hid_write_report_t{ .struct_size = @sizeOf(c.allblue_hid_write_report_t) };
    const callback = if (options.on_submitted != null) &WriteReportOptions.submitted else null;
    try device.check(c.allblue_hid_prepared_output_write_report(ticket, id, payload.ptr, payload.len, callback, @constCast(&options), &report));
    return .{
        .outcome = @enumFromInt(report.outcome),
        .confirmation = @enumFromInt(report.confirmation),
        .confirmed_bytes = report.confirmed_bytes,
        .submitted_unknown_bytes = if (report.submitted_unknown_bytes == std.math.maxInt(usize)) null else report.submitted_unknown_bytes,
        .unsubmitted_bytes = report.unsubmitted_bytes,
        .observes_submission = report.observes_submission != 0,
        .failure = if (device.check(report.status)) null else |err| err,
    };
}
