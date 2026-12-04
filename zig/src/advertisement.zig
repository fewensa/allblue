const std = @import("std");
const c = @import("c.zig").abi;
const Allocator = std.mem.Allocator;

pub const ManufacturerRecord = struct {
    company_id: u16,
    data: []const u8,

    fn read(device: *const c.allblue_device_t, i: usize) ManufacturerRecord {
        var record: c.allblue_ble_manufacturer_record_t = undefined;
        // The index was bounds checked against the same immutable advertisement.
        std.debug.assert(c.allblue_device_ble_manufacturer_record(device, i, &record) == c.ALLBLUE_OK);
        return .{ .company_id = record.company_id, .data = record.data[0..record.data_len] };
    }

    fn clone(self: ManufacturerRecord, a: Allocator) !ManufacturerRecord {
        return .{ .company_id = self.company_id, .data = try a.dupe(u8, self.data) };
    }

    fn free(self: ManufacturerRecord, a: Allocator) void {
        a.free(self.data);
    }
};

pub const ServiceRecord = struct {
    uuid: []const u8,
    data: []const u8,

    fn read(device: *const c.allblue_device_t, i: usize) ServiceRecord {
        var record: c.allblue_ble_service_data_t = undefined;
        std.debug.assert(c.allblue_device_ble_service_data(device, i, &record) == c.ALLBLUE_OK);
        return .{ .uuid = record.uuid[0..record.uuid_len], .data = record.data[0..record.data_len] };
    }

    fn clone(self: ServiceRecord, a: Allocator) !ServiceRecord {
        const uuid = try a.dupe(u8, self.uuid);
        errdefer a.free(uuid);
        return .{ .uuid = uuid, .data = try a.dupe(u8, self.data) };
    }

    fn free(self: ServiceRecord, a: Allocator) void {
        a.free(self.uuid);
        a.free(self.data);
    }
};

/// Callback views borrow their device. Device snapshots and clones own the records.
pub fn Records(comptime Record: type) type {
    return struct {
        len: usize = 0,
        device: ?*const c.allblue_device_t = null,
        records: []const Record = &.{},

        pub fn get(self: @This(), i: usize) Record {
            std.debug.assert(i < self.len);
            return if (self.device) |d| Record.read(d, i) else self.records[i];
        }

        pub fn clone(self: @This(), a: Allocator) Allocator.Error!@This() {
            const out = try a.alloc(Record, self.len);
            errdefer a.free(out);
            for (out, 0..) |*dst, i| {
                dst.* = self.get(i).clone(a) catch |err| {
                    for (out[0..i]) |record| record.free(a);
                    return err;
                };
            }
            return .{ .len = out.len, .records = out };
        }

        pub fn deinit(self: @This(), a: Allocator) void {
            for (self.records) |record| record.free(a);
            a.free(self.records);
        }
    };
}
