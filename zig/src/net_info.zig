const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");

/// Owned socket endpoints, including port and IPv6 scope when reported.
pub const NetInfo = struct {
    local: ?std.net.Address,
    remote: ?std.net.Address,

    fn address(text: []const u8, port: u16, scope: u32) errors.Error!?std.net.Address {
        const ip = std.mem.sliceTo(text, 0);
        if (ip.len == 0) return null;
        var addr = std.net.Address.parseIp(ip, port) catch return error.InvalidArg;
        if (addr.any.family == std.posix.AF.INET6) addr.in6.sa.scope_id = scope;
        return addr;
    }

    pub fn read(raw: *c.allblue_channel_t) errors.Error!NetInfo {
        var info: c.allblue_net_info_t = undefined;
        try errors.check(c.allblue_channel_net_info(raw, &info));
        return .{
            .local = try address(&info.local_ip, info.local_port, info.local_scope_id),
            .remote = try address(&info.remote_ip, info.remote_port, info.remote_scope_id),
        };
    }
};
