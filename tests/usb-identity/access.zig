const std = @import("std");
const sdk = @import("allblue");
const expect = std.testing.expect;

fn expectFailure(ep: sdk.Endpoint, interactive: bool, expected: sdk.Error) !void {
    if (sdk.ALLBlue.openWithOptions(ep, .{ .interactive = interactive })) |value| {
        var channel = value;
        channel.close();
        return error.OpenedUnexpectedChannel;
    } else |err| try std.testing.expectEqual(expected, err);
}

fn nativeFd() !void {
    const file = try std.fs.openFileAbsolute("/dev/null", .{});
    defer file.close();
    const ep: sdk.Endpoint = .{ .usb = .{ .vid = 0x1209, .pid = 1, .android_fd = file.handle, .device_id = "borrowed-fd" } };
    for ([_]bool{ false, true }) |interactive| {
        try expectFailure(ep, interactive, error.InvalidArg);
        _ = try file.stat();
    }
}

pub fn main() !void {
    var args = std.process.args();
    _ = args.skip();
    if (args.next()) |arg| {
        if (std.mem.eql(u8, arg, "--native-fd")) return nativeFd();
        return error.UnknownArgument;
    }
    const allocator = std.heap.page_allocator;
    const rows = try sdk.devices(allocator, .usb, null);
    defer sdk.freeDevices(allocator, rows);
    try expect(rows.len == 2);
    for (rows, "AB") |row, tag| {
        try std.testing.expectEqualStrings(if (tag == 'A') "attachment-a" else "attachment-b", row.id);
        try expect(row.detail.usb.serial_number == null);
        const ep = row.toEndpoint();
        try expectFailure(ep, false, error.Permission);
        if (std.posix.getenv("USB_FIXTURE_REPLY")) |reply| {
            try expectFailure(ep, true, if (std.mem.eql(u8, reply, "denied")) error.Permission else error.Timeout);
            continue;
        }
        {
            var channel = try sdk.ALLBlue.openWithOptions(ep, .{ .interactive = true });
            defer channel.close();
            try channel.write("S", .default);
            var bytes: [1]u8 = undefined;
            try channel.readExact(&bytes, 2000);
            try expect(bytes[0] == tag);
        }
        if (tag == 'A') try expectFailure(ep, true, error.NotFound);
    }
}
