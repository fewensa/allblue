const c = @import("c.zig").abi;
const Transport = @import("types.zig").Transport;

/// Bitmask of concrete transports available in the linked library.
pub fn supportedTransports() u32 {
    return c.allblue_supported_transports();
}

pub fn supportsTransport(transport: Transport) bool {
    const mask = supportedTransports();
    if (transport == .all) return mask != 0;
    return mask & (@as(u32, 1) << @as(u5, @intCast(@intFromEnum(transport)))) != 0;
}
