const std = @import("std");
const sdk = @import("allblue");
const t = std.testing;

const command: sdk.BleWriteTarget = .{ .characteristic_uuid = "fff6", .with_response = false };
const request: sdk.BleWriteTarget = .{ .characteristic_uuid = "fff6", .with_response = true };

const Job = struct {
    channel: *sdk.Channel,
    result: sdk.Error!sdk.WriteReport = undefined,
    callbacks: usize = 0,

    fn submitted(ctx: ?*anyopaque) void {
        const self: *Job = @ptrCast(@alignCast(ctx));
        self.callbacks += 1;
    }

    fn send(self: *Job) void {
        const payload = [_]u8{0x5a} ** 4096;
        self.result = self.channel.writeReport(&payload, .{ .ble_target = command, .mode = .chunked, .context = self, .on_submitted = submitted });
    }
};

pub fn verify(channel: *sdk.Channel) !void {
    var job = Job{ .channel = channel };
    const worker = try std.Thread.spawn(.{}, Job.send, .{&job});
    {
        defer worker.join();
        defer channel.cancelWrites() catch unreachable;
        var marker: [1]u8 = undefined;
        try channel.readExact(&marker, 3000);
        try t.expectEqual(@as(u8, 0xA7), marker[0]);
    }
    const stopped = try job.result;
    try t.expectEqual(sdk.WriteOutcome.cancelled, stopped.outcome);
    try t.expect(stopped.confirmed_bytes > 0 and stopped.unsubmitted_bytes > 0);
    try t.expectEqual(@as(?usize, 0), stopped.submitted_unknown_bytes);
    try t.expectEqual(@as(usize, 4096), stopped.confirmed_bytes + stopped.unsubmitted_bytes);
    try t.expectEqual(@as(usize, 0), job.callbacks);

    var options = sdk.WriteReportOptions{ .ble_target = request, .context = &job, .on_submitted = Job.submitted };
    const receipt = [_]u8{ 0xa1, @truncate(stopped.confirmed_bytes), @intCast(stopped.confirmed_bytes >> 8) };
    const ack = try channel.writeReport(&receipt, options);
    try t.expectEqual(sdk.WriteOutcome.success, ack.outcome);
    try t.expectEqual(sdk.WriteConfirmation.peer_acknowledged, ack.confirmation);
    try t.expect(ack.confirmed_bytes == receipt.len and !ack.observes_submission and job.callbacks == 0);
    options.ble_target = command;
    const accepted = try channel.writeReport(&.{0xc1}, options);
    try t.expectEqual(sdk.WriteOutcome.success, accepted.outcome);
    try t.expectEqual(sdk.WriteConfirmation.os_accepted, accepted.confirmation);
    try t.expect(accepted.confirmed_bytes == 1 and accepted.observes_submission and job.callbacks == 1);
}
