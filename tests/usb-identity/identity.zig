const std = @import("std");
const sdk = @import("allblue");

pub fn main() !void {
    const allocator = std.heap.page_allocator;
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
