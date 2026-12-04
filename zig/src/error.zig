const std = @import("std");
const c = @import("c.zig").abi;

const cancelled_status: i32 = -11;

pub const Error = error{ InvalidArg, NotFound, Permission, Timeout, Disconnected, PacketTooBig, Unsupported, Busy, Io, Internal, Cancelled };

pub fn check(code: i32) Error!void {
    return switch (code) {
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
        cancelled_status => error.Cancelled,
        else => error.Internal,
    };
}

/// Borrowed until the next native call on this thread.
pub fn lastErrorMessage() []const u8 {
    const message = c.allblue_last_error_message();
    return if (message == null) "" else std.mem.span(message);
}

pub fn status(err: Error) i32 {
    return switch (err) {
        error.InvalidArg => c.ALLBLUE_ERR_INVALID_ARG,
        error.NotFound => c.ALLBLUE_ERR_NOT_FOUND,
        error.Permission => c.ALLBLUE_ERR_PERMISSION,
        error.Timeout => c.ALLBLUE_ERR_TIMEOUT,
        error.Disconnected => c.ALLBLUE_ERR_DISCONNECTED,
        error.PacketTooBig => c.ALLBLUE_ERR_PACKET_TOO_BIG,
        error.Unsupported => c.ALLBLUE_ERR_UNSUPPORTED,
        error.Busy => c.ALLBLUE_ERR_BUSY,
        error.Io => c.ALLBLUE_ERR_IO,
        error.Internal => c.ALLBLUE_ERR_INTERNAL,
        error.Cancelled => cancelled_status,
    };
}
