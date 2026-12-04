const std = @import("std");
const hid = @import("allblue_hid");

test "the HID registration reports a terminal provider failure" {
    const Ignore = struct {
        fn arrival(_: *u8, _: hid.ALLBlueHidInfo) void {}
    };
    var ctx: u8 = 0;
    var scan = try hid.ALLBlueHidDevice.discover(&ctx, null, Ignore.arrival);
    defer scan.cancel();
    try std.testing.expectError(error.Io, scan.checkStatus());
    scan.cancel();
    try std.testing.expectError(error.Cancelled, scan.checkStatus());
}
