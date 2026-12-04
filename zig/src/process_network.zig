const c = @import("c.zig").abi;
const errors = @import("error.zig");
const NetworkBinding = @import("net.zig").NetworkBinding;
const hotspot = @import("hotspot.zig");

/// Owns an explicit process-default network lease.
pub const ProcessNetworkBinding = struct {
    raw: ?*c.allblue_process_network_lease_t,

    pub fn acquire(binding: NetworkBinding) errors.Error!ProcessNetworkBinding {
        const selected = binding.native();
        var raw: ?*c.allblue_process_network_lease_t = null;
        try errors.check(c.allblue_process_network_acquire(&selected, &raw));
        return .{ .raw = raw orelse return error.Internal };
    }

    pub fn acquireWifi(config: hotspot.WifiHotspotConfig, interactive: bool) errors.Error!ProcessNetworkBinding {
        const wifi = config.native();
        var raw: ?*c.allblue_process_network_lease_t = null;
        try errors.check(c.allblue_process_network_acquire_wifi(&wifi, @intFromBool(interactive), &raw));
        return .{ .raw = raw orelse return error.Internal };
    }

    /// A failed restoration leaves the lease available for a retry.
    pub fn close(self: *ProcessNetworkBinding) errors.Error!void {
        const raw = self.raw orelse return;
        try errors.check(c.allblue_process_network_release(raw));
        self.raw = null;
    }

    /// Releases the lease with best-effort restoration.
    pub fn deinit(self: *ProcessNetworkBinding) void {
        const raw = self.raw orelse return;
        c.allblue_process_network_free(raw);
        self.raw = null;
    }
};
