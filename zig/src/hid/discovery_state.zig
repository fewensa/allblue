const c = @import("c.zig").abi;
const errors = @import("device.zig");

pub fn isDiscovering() errors.Error!bool {
    var state: u8 = 0;
    try errors.check(c.allblue_hid_is_discovering(&state));
    return state != 0;
}

pub fn watchDiscoveryState() errors.Error!DiscoveryStateWatcher {
    var handle: ?*c.allblue_hid_discovery_state_watcher_t = null;
    try errors.check(c.allblue_hid_watch_discovery_state(&handle));
    return .{ .raw = handle.? };
}

pub const DiscoveryStateWatcher = struct {
    raw: *c.allblue_hid_discovery_state_watcher_t,

    /// Read the initial state, then transitions. Null means stopped or (when polling) empty.
    pub fn next(self: DiscoveryStateWatcher, wait: bool) errors.Error!?bool {
        var state: i32 = -1;
        try errors.check(c.allblue_hid_discovery_state_next(self.raw, @intFromBool(wait), &state));
        return if (state < 0) null else state != 0;
    }

    /// Safe to call while another thread is blocked in next().
    pub fn stop(self: DiscoveryStateWatcher) void {
        c.allblue_hid_discovery_state_stop(self.raw);
    }

    /// Call once after all readers and stop calls have returned.
    pub fn deinit(self: DiscoveryStateWatcher) void {
        c.allblue_hid_discovery_state_free(self.raw);
    }
};
