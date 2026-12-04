const std = @import("std");
const c = @import("c.zig").abi;
const errors = @import("error.zig");
const Channel = @import("channel.zig").Channel;
const WriteMode = @import("types.zig").WriteMode;

pub const AdapterState = enum(i32) { unknown, on, off, unauthorized, unsupported };
pub const Mtu = struct {
    att_mtu: ?u32,
    max_write_payload: ?u32,
    peer_limit: ?u32,
    effective_payload: ?u32,

    fn from(raw: c.allblue_ble_mtu_t) Mtu {
        return .{
            .att_mtu = optional(raw.att_mtu),
            .max_write_payload = optional(raw.max_write_payload),
            .peer_limit = optional(raw.peer_limit),
            .effective_payload = optional(raw.effective_payload),
        };
    }

    fn optional(n: u32) ?u32 {
        return if (n == 0) null else n;
    }
};

pub const ProfileUuid = struct {
    bytes: [37]u8,
    pub fn init(text: []const u8) errors.Error!ProfileUuid {
        if (text.len == 0 or text.len > 36 or std.mem.indexOfScalar(u8, text, 0) != null) return error.InvalidArg;
        var id = ProfileUuid{ .bytes = [_]u8{0} ** 37 };
        @memcpy(id.bytes[0..text.len], text);
        return id;
    }
    pub fn slice(self: *const ProfileUuid) []const u8 {
        return std.mem.sliceTo(&self.bytes, 0);
    }
};
pub const ProfileInfo = struct {
    service_uuid: ProfileUuid,
    write_uuid: ProfileUuid,
    notify_uuid: ?ProfileUuid,
    flow_uuid: ?ProfileUuid,
    write_with_response: bool,
    write_mode: WriteMode,
};

pub const ReadOptions = struct { service_uuid: ?[:0]const u8 = null, timeout_ms: u32 = 2000 };

pub const BleChannel = struct {
    channel: *Channel,

    /// The caller owns the returned bytes. Perform one GATT read, including for a long value.
    pub fn readCharacteristic(self: BleChannel, allocator: std.mem.Allocator, characteristic: [:0]const u8, options: ReadOptions) ![]u8 {
        const raw = try self.channel.borrow();
        defer self.channel.lock.unlockShared();
        var value: [512]u8 = undefined;
        var n: usize = undefined;
        try errors.check(c.allblue_ble_read_characteristic(raw, if (options.service_uuid) |id| id.ptr else null, characteristic.ptr, &value, value.len, options.timeout_ms, &n));
        return allocator.dupe(u8, value[0..n]);
    }

    pub fn mtu(self: BleChannel) errors.Error!Mtu {
        const raw = try self.channel.borrow();
        defer self.channel.lock.unlockShared();
        var value: c.allblue_ble_mtu_t = undefined;
        try errors.check(c.allblue_ble_mtu(raw, &value));
        return Mtu.from(value);
    }

    pub fn profileInfo(self: BleChannel) errors.Error!ProfileInfo {
        const raw = try self.channel.borrow();
        defer self.channel.lock.unlockShared();
        var p: c.allblue_ble_profile_info_t = undefined;
        try errors.check(c.allblue_ble_profile_info(raw, &p));
        return .{
            .service_uuid = .{ .bytes = p.service_uuid },
            .write_uuid = .{ .bytes = p.write_uuid },
            .notify_uuid = if (p.notify_uuid[0] == 0) null else .{ .bytes = p.notify_uuid },
            .flow_uuid = if (p.flow_uuid[0] == 0) null else .{ .bytes = p.flow_uuid },
            .write_with_response = p.write_with_response != 0,
            .write_mode = @enumFromInt(p.write_mode),
        };
    }

    pub fn watchMtu(self: BleChannel) errors.Error!Observer(Mtu) {
        const raw = try self.channel.borrow();
        defer self.channel.lock.unlockShared();
        var observer: ?*c.allblue_ble_observer_t = null;
        try errors.check(c.allblue_ble_watch_mtu(raw, &observer));
        return .{ .raw = observer.? };
    }
};

pub const ALLBlueBle = struct {
    pub fn adapterState() errors.Error!AdapterState {
        var state: i32 = undefined;
        try errors.check(c.allblue_ble_adapter_state(&state));
        return @enumFromInt(state);
    }

    pub fn watchAdapterState() errors.Error!Observer(AdapterState) {
        var raw: ?*c.allblue_ble_observer_t = null;
        try errors.check(c.allblue_ble_watch_adapter_state(&raw));
        return .{ .raw = raw.? };
    }
};

/// One consumer calls next(). Another thread may cancel or deinit to wake it.
pub fn Observer(comptime T: type) type {
    return struct {
        raw: ?*c.allblue_ble_observer_t,
        lock: std.Thread.RwLock = .{},

        pub fn next(self: *@This(), timeout_ms: u32) errors.Error!T {
            self.lock.lockShared();
            defer self.lock.unlockShared();
            const raw = self.raw orelse return error.Cancelled;
            if (T == AdapterState) {
                var state: i32 = undefined;
                try errors.check(c.allblue_ble_adapter_state_next(raw, timeout_ms, &state));
                return @enumFromInt(state);
            } else {
                var value: c.allblue_ble_mtu_t = undefined;
                try errors.check(c.allblue_ble_mtu_next(raw, timeout_ms, &value));
                return Mtu.from(value);
            }
        }

        pub fn cancel(self: *@This()) void {
            self.lock.lockShared();
            defer self.lock.unlockShared();
            if (self.raw) |raw| c.allblue_ble_observer_cancel(raw);
        }

        pub fn deinit(self: *@This()) void {
            self.cancel();
            self.lock.lock();
            defer self.lock.unlock();
            if (self.raw) |raw| c.allblue_ble_observer_free(raw);
            self.raw = null;
        }
    };
}

pub const UuidMatch = extern struct {
    kind: enum(i32) { exact, prefix, pattern } = .exact,
    value: ?[*:0]const u8 = null,

    pub fn exact(uuid: [:0]const u8) UuidMatch {
        return .{ .value = uuid.ptr };
    }
    pub fn prefix(text: [:0]const u8) UuidMatch {
        return .{ .kind = .prefix, .value = text.ptr };
    }
    pub fn pattern(glob: [:0]const u8) UuidMatch {
        return .{ .kind = .pattern, .value = glob.ptr };
    }
};

pub const ProfileCandidate = extern struct {
    service: UuidMatch,
    write: UuidMatch,
    notify: UuidMatch = .{},
    flow: UuidMatch = .{},
};

comptime {
    std.debug.assert(@sizeOf(ProfileCandidate) == @sizeOf(c.allblue_ble_profile_candidate_t));
    std.debug.assert(@alignOf(ProfileCandidate) == @alignOf(c.allblue_ble_profile_candidate_t));
    std.debug.assert(@offsetOf(UuidMatch, "value") == @offsetOf(c.allblue_ble_uuid_match_t, "value"));
}
