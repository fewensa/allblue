const std = @import("std");
const c = @import("c.zig").abi;

pub const Error = error{ InvalidArg, NotFound, Permission, Timeout, Disconnected, PacketTooBig, Unsupported, Busy, Io, Internal };

pub fn check(status: i32) Error!void {
    return switch (status) {
        c.ALLBLUE_OK => {},
        c.ALLBLUE_ERR_INVALID_ARG => error.InvalidArg,
        c.ALLBLUE_ERR_NOT_FOUND => error.NotFound,
        c.ALLBLUE_ERR_PERMISSION => error.Permission,
        c.ALLBLUE_ERR_TIMEOUT => error.Timeout,
        c.ALLBLUE_ERR_DISCONNECTED => error.Disconnected,
        c.ALLBLUE_ERR_PACKET_TOO_BIG => error.PacketTooBig,
        c.ALLBLUE_ERR_UNSUPPORTED => error.Unsupported,
        c.ALLBLUE_ERR_BUSY => error.Busy,
        c.ALLBLUE_ERR_IO => error.Io,
        c.ALLBLUE_ERR_INTERNAL => error.Internal,
        else => error.Internal,
    };
}

/// Borrowed until the next native call on this thread.
pub fn lastErrorMessage() []const u8 {
    const message = c.allblue_last_error_message();
    return if (message == null) "" else std.mem.span(message);
}
