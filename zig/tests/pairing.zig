const std = @import("std");
const sdk = @import("allblue");
const t = std.testing;

const Challenge = struct {
    device: [:0]const u8,
    kind: ?sdk.PairingKind,
    answer: sdk.PairingReply,
    seen: bool = false,
    cancel: ?sdk.PairingControl = null,
    late: bool = false,

    fn handle(data: ?*anyopaque, prompt: sdk.PairingPrompt) sdk.Error!sdk.PairingReply {
        const self: *Challenge = @ptrCast(@alignCast(data orelse return error.InvalidArg));
        self.seen = true;
        if (!std.mem.eql(u8, self.device, prompt.device_id) or self.kind != prompt.kind) return error.InvalidArg;
        if (prompt.kind == .confirm and prompt.passkey != 321456) return error.InvalidArg;
        if (prompt.kind == .request_pin and prompt.passkey != null) return error.InvalidArg;
        if (prompt.kind == .display_pin and !std.mem.eql(u8, prompt.display_pin orelse "", "0042")) return error.InvalidArg;
        if (self.cancel) |control| control.cancel();
        if (self.late) std.Thread.sleep(350 * std.time.ns_per_ms);
        return self.answer;
    }
};

test "pairing challenge preserves exact identity, replies, and host capability" {
    if (!std.process.hasEnvVarConstant("ALLBLUE_PAIRING_FIXTURE")) return error.SkipZigTest;
    const cases = [_]struct { Challenge, sdk.AccessStatus }{
        .{ .{ .device = "00:11:22:33:44:55", .kind = .confirm, .answer = .accept }, .ready },
        .{ .{ .device = "00:11:22:33:44:66", .kind = .request_pin, .answer = .{ .pin = "1234" } }, .ready },
        .{ .{ .device = "00:11:22:33:44:67", .kind = .display_pin, .answer = .accept }, .ready },
        .{ .{ .device = "00:11:22:33:44:68", .kind = null, .answer = .reject }, .ready },
        .{ .{ .device = "00:11:22:33:44:69", .kind = null, .answer = .reject }, .unsupported },
        .{ .{ .device = "00:11:22:33:44:55", .kind = .confirm, .answer = .reject }, .denied },
        .{ .{ .device = "00:11:22:33:44:55", .kind = .confirm, .answer = .cancel }, .cancelled },
    };
    for (cases) |item| {
        var challenge = item[0];
        const request: sdk.AccessRequest = .{ .pair = .{ .device_id = challenge.device } };
        const options: sdk.AccessOptions = .{
            .allocator = t.allocator,
            .pairing = .{ .context = &challenge, .handler = Challenge.handle, .timeout_ms = 1000 },
        };
        const passive = try sdk.ALLBlue.accessStatusWithOptions(request, options);
        defer passive.deinit();
        try t.expectEqual(sdk.AccessStatus.pairing_needed, passive.status);
        try t.expect(!challenge.seen);
        const result = try sdk.ALLBlue.requestAccessWithOptions(request, options);
        defer result.deinit();
        try t.expectEqual(item[1], result.status);
        try t.expectEqual(challenge.kind != null, challenge.seen);
        if (item[1] == .ready) {
            try t.expectEqualStrings(challenge.device, result.endpoint.?.classic.device_id);
            if (challenge.kind == .confirm and std.process.hasEnvVarConstant("ALLBLUE_PAIRING_PEER_CASES")) {
                var channel = try sdk.ALLBlue.openWithOptions(result.endpoint.?, .{ .interactive = false });
                defer channel.close();
                try channel.write("C", .default);
                var echo: [1]u8 = undefined;
                try channel.readExact(&echo, 2000);
                try t.expectEqualStrings("C", &echo);
            }
        } else try t.expect(result.endpoint == null);
    }
}

test "pairing cancellation and deadline ignore a late reply" {
    if (!std.process.hasEnvVarConstant("ALLBLUE_PAIRING_FIXTURE")) return error.SkipZigTest;
    for ([_]bool{ false, true }) |cancel| {
        const control = try sdk.PairingControl.init(250);
        defer control.deinit();
        var challenge: Challenge = .{
            .device = "00:11:22:33:44:55",
            .kind = .confirm,
            .answer = .accept,
            .cancel = if (cancel) control else null,
            .late = true,
        };
        const result = try sdk.ALLBlue.requestAccessWithOptions(.{ .pair = .{ .device_id = challenge.device } }, .{
            .allocator = t.allocator,
            .pairing = .{ .context = &challenge, .handler = Challenge.handle, .control = control },
        });
        defer result.deinit();
        try t.expect(challenge.seen);
        try t.expectEqual(if (cancel) sdk.AccessStatus.cancelled else .timeout, result.status);
        try t.expect(result.endpoint == null);
    }
}
