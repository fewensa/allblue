const std = @import("std");
const allblue = @import("allblue");

pub fn main() !void {
    const port = try std.fmt.parseInt(u16, std.posix.getenv("TCP_PORT") orelse return error.MissingPort, 10);
    var channel = try allblue.open(.{ .tcp = .{ .host = "127.0.0.1", .port = port } });
    defer channel.close();
    try channel.write("A", .default);
    var reply: [1]u8 = undefined;
    try channel.readExact(&reply, 5000);
    if (reply[0] != 'B') return error.WrongReply;
}
