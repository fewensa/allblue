const std = @import("std");
const sdk = @import("allblue");
const posix = std.posix;

extern "c" fn posix_openpt(flags: c_int) c_int;
extern "c" fn grantpt(fd: c_int) c_int;
extern "c" fn unlockpt(fd: c_int) c_int;
extern "c" fn ptsname_r(fd: c_int, buf: [*]u8, len: usize) c_int;

pub fn roundTrip() !void {
    const flags = posix.O{ .ACCMODE = .RDWR, .NOCTTY = true, .CLOEXEC = true };
    const master = posix_openpt(@bitCast(flags));
    try std.testing.expect(master >= 0);
    defer posix.close(master);
    try std.testing.expectEqual(@as(c_int, 0), grantpt(master));
    try std.testing.expectEqual(@as(c_int, 0), unlockpt(master));
    var path: [128]u8 = undefined;
    try std.testing.expectEqual(@as(c_int, 0), ptsname_r(master, &path, path.len));
    var ch = try sdk.open(.{ .serial = .{ .path = std.mem.span(@as([*:0]const u8, @ptrCast(&path))) } });
    defer ch.close();
    const payload = "port\x00data";
    try std.testing.expectEqual(payload.len, try posix.write(master, payload));
    var buf: [payload.len]u8 = undefined;
    try ch.readExact(&buf, 2000);
    try std.testing.expectEqualSlices(u8, payload, &buf);
    try ch.write(payload, .default);
    var received: usize = 0;
    while (received < buf.len) {
        var fds = [_]posix.pollfd{.{ .fd = master, .events = posix.POLL.IN, .revents = 0 }};
        try std.testing.expectEqual(@as(usize, 1), try posix.poll(&fds, 2000));
        const count = try posix.read(master, buf[received..]);
        try std.testing.expect(count > 0);
        received += count;
    }
    try std.testing.expectEqualSlices(u8, payload, &buf);
}
