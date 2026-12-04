const std = @import("std");
const sdk = @import("allblue");

pub fn main() !void {
    const allocator = std.heap.page_allocator;
    var watcher = try sdk.watchUsbHotplug();
    defer watcher.close();
    for ([_]sdk.UsbHotplugKind{ .attached, .permission_granted, .detached }) |kind| {
        const event = (try watcher.next(allocator, 0)) orelse return error.MissingEvent;
        defer event.device.deinit(allocator);
        const usb = event.device.detail.usb;
        try std.testing.expectEqual(kind, event.kind);
        try std.testing.expectEqualStrings("attachment-a", event.device.id);
        try std.testing.expectEqualStrings("/dev/bus/usb/001/004", usb.device_name.?);
        try std.testing.expect(usb.interfaces[0].number == 4 and (usb.serial_number == null) == (kind == .attached));
    }
    const rows = try sdk.devices(allocator, .usb, null);
    defer sdk.freeDevices(allocator, rows);
    for ([_][]const u8{ "&AAA&", "&BBB&" }, "AB") |marker, receipt| {
        const ep = for (rows) |row| {
            if (std.mem.indexOf(u8, row.id, marker) != null) break row.toEndpoint();
        } else return error.MissingFixture;
        {
            var channel = try sdk.ALLBlue.open(ep);
            defer channel.close();
            try channel.write("S", .default);
            var reply: [1]u8 = undefined;
            try channel.readExact(&reply, 2000);
            try std.testing.expectEqual(receipt, reply[0]);
        }
        if (receipt == 'A') {
            if (sdk.ALLBlue.open(ep)) |value| {
                var stale = value;
                stale.close();
                return error.StaleSelectorOpened;
            } else |err| try std.testing.expect(err == error.NotFound);
        }
    }
}
