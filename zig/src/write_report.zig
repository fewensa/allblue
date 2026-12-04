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
pub const BleWriteTarget = struct {
    characteristic_uuid: ?[:0]const u8 = null,
    with_response: ?bool = null,
};
pub const WriteReportOptions = struct {
    ble_target: ?BleWriteTarget = null,
    mode: WriteMode = .default,
    on_submitted: ?*const fn (?*anyopaque) void = null,
    context: ?*anyopaque = null,

    fn submitted(ctx: ?*anyopaque) callconv(.c) void {
        const self: *const WriteReportOptions = @ptrCast(@alignCast(ctx));
        self.on_submitted.?(self.context);
    }
};
pub fn write(ticket: *c.allblue_prepared_write_t, bytes: []const u8, options: WriteReportOptions) errors.Error!WriteReport {
    var report = c.allblue_write_report_t{ .struct_size = @sizeOf(c.allblue_write_report_t) };
    const submitted = if (options.on_submitted != null) &WriteReportOptions.submitted else null;
    const mode = @intFromEnum(options.mode);
    if (options.ble_target) |target| {
        if (target.characteristic_uuid) |uuid| if (std.mem.indexOfScalar(u8, uuid, 0) != null) return error.InvalidArg;
        const uuid = if (target.characteristic_uuid) |id| id.ptr else null;
        const response: i32 = if (target.with_response) |value| @intFromBool(value) else -1;
        try errors.check(c.allblue_ble_prepared_write_report(ticket, uuid, response, mode, bytes.ptr, bytes.len, submitted, @constCast(&options), &report));
    } else {
        try errors.check(c.allblue_prepared_write_report(ticket, bytes.ptr, bytes.len, mode, submitted, @constCast(&options), &report));
    }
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
