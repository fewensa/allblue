const std = @import("std");
const Allocator = std.mem.Allocator;
const c = @import("c.zig").abi;
const Endpoint = @import("endpoint.zig").Endpoint;
const Transport = @import("types.zig").Transport;

const Strings = []const [*:0]const u8;

const advertisement = @import("advertisement.zig");

pub const BleDetail = struct {
    local_name: ?[:0]const u8 = null,
    address: ?[:0]const u8 = null,
    tx_power_dbm: ?i16 = null,
    manufacturer_records: advertisement.Records(advertisement.ManufacturerRecord) = .{},
    service_data: advertisement.Records(advertisement.ServiceRecord) = .{},
    rssi: i16,
    connectable: bool,
    manufacturer_company_id: u16,
    manufacturer_data: []const u8,
    service_uuids: Strings,
};
pub const ClassicDetail = struct { rssi: i16, paired: bool, service_uuids: Strings };
pub const UsbInterfaceDescriptor = c.allblue_usb_interface_t;
pub const UsbDetail = struct {
    vid: u16, pid: u16, interface_number: i32, serial_number: ?[:0]const u8,
    device_name: ?[:0]const u8 = null, interfaces: []const UsbInterfaceDescriptor = &.{},
};

fn usbInterfaces(raw: *const c.allblue_device_t) []const UsbInterfaceDescriptor {
    if (raw.path == null) return &.{};
    var items: [*c]const UsbInterfaceDescriptor = null;
    var count: usize = 0;
    if (c.allblue_device_usb_interfaces(raw, &items, &count) != c.ALLBLUE_OK or count == 0) return &.{};
    return items[0..count];
}
pub const SerialDetail = struct { path: [:0]const u8, vid: u16, pid: u16, serial_number: ?[:0]const u8 };
pub const DeviceDetail = union(enum) { net: @import("net.zig").NetDetail, ble: BleDetail, classic: ClassicDetail, usb: UsbDetail, serial: SerialDetail };

fn optionalString(s: [*c]const u8) ?[:0]const u8 {
    return if (s == null) null else std.mem.span(s);
}

fn copyOptional(a: Allocator, s: ?[:0]const u8) Allocator.Error!?[:0]const u8 {
    return if (s) |value| try a.dupeZ(u8, value) else null;
}

fn copyStrings(a: Allocator, strings: Strings) !Strings {
    const out = try a.alloc([*:0]const u8, strings.len);
    errdefer a.free(out);
    var completed: usize = 0;
    errdefer for (out[0..completed]) |s| a.free(std.mem.span(s));
    for (strings, out) |s, *dst| {
        dst.* = (try a.dupeZ(u8, std.mem.span(s))).ptr;
        completed += 1;
    }
    return out;
}

fn freeStrings(a: Allocator, strings: Strings) void {
    for (strings) |s| a.free(std.mem.span(s));
    a.free(strings);
}

fn borrowedBle(raw: *const c.allblue_device_t, strings: Strings) BleDetail {
    var ad: c.allblue_ble_advertisement_t = undefined;
    std.debug.assert(c.allblue_device_ble_advertisement(raw, &ad) == c.ALLBLUE_OK);
    return .{
        .rssi = raw.rssi,
        .connectable = raw.connectable != 0,
        .manufacturer_company_id = raw.manufacturer_company_id,
        .manufacturer_data = if (raw.manufacturer_data_len == 0) &.{} else raw.manufacturer_data[0..raw.manufacturer_data_len],
        .service_uuids = strings,
        .local_name = optionalString(ad.metadata.local_name),
        .address = optionalString(ad.address),
        .tx_power_dbm = if (ad.metadata.has_tx_power_level == 0) null else ad.metadata.tx_power_level,
        .manufacturer_records = .{ .device = raw, .len = ad.manufacturer_record_count },
        .service_data = .{ .device = raw, .len = ad.metadata.service_data_count },
    };
}

pub const ALLBlueDevice = struct {
    id: [:0]const u8,
    name: ?[:0]const u8,
    transport: Transport,
    detail: DeviceDetail,

    pub fn toEndpoint(self: ALLBlueDevice) Endpoint {
        return switch (self.detail) {
            .net => |d| switch (d.protocol) {
                .tcp => .{ .tcp = .{ .host = d.host, .port = d.port, .bind = d.bind } },
                .udp => .{ .udp = .{ .remote_host = d.host, .remote_port = d.port, .bind = d.bind } },
            },
            .ble => .{ .ble = .{ .device_id = self.id } },
            .classic => .{ .classic = .{ .device_id = self.id } },
            .usb => |d| .{ .usb = .{ .device_id = self.id, .vid = d.vid, .pid = d.pid, .serial_number = d.serial_number, .interface_number = d.interface_number } },
            .serial => |d| .{ .serial = .{ .path = d.path, .vid = d.vid, .pid = d.pid } },
        };
    }

    pub fn borrowed(raw: *const c.allblue_device_t) ALLBlueDevice {
        const transport: Transport = @enumFromInt(raw.transport);
        const strings: Strings = if (raw.service_uuids_len == 0) &.{} else @as([*]const [*:0]const u8, @ptrCast(raw.service_uuids))[0..raw.service_uuids_len];
        const id = std.mem.span(raw.id);
        return .{
            .id = id,
            .name = optionalString(raw.name),
            .transport = transport,
            .detail = switch (transport) {
                .ble => .{ .ble = borrowedBle(raw, strings) },
                .classic => .{ .classic = .{
                    .rssi = raw.rssi,
                    .paired = raw.paired != 0,
                    .service_uuids = strings,
                } },
                .usb => .{ .usb = .{
                    .device_name = optionalString(raw.path),
                    .interfaces = usbInterfaces(raw),
                    .vid = raw.vid,
                    .pid = raw.pid,
                    .interface_number = raw.interface_number,
                    .serial_number = optionalString(raw.serial_number),
                } },
                .serial => .{ .serial = .{
                    .vid = raw.vid,
                    .pid = raw.pid,
                    .path = optionalString(raw.path) orelse id,
                    .serial_number = optionalString(raw.serial_number),
                } },
                // Network results arrive through the dedicated detail callback.
                .net, .all => unreachable,
            },
        };
    }

    pub fn clone(self: ALLBlueDevice, a: Allocator) Allocator.Error!ALLBlueDevice {
        var copy = self;
        copy.id = try a.dupeZ(u8, self.id);
        errdefer a.free(copy.id);
        copy.name = try copyOptional(a, self.name);
        errdefer if (copy.name) |s| a.free(s);
        switch (copy.detail) {
            .net => |*d| d.* = try d.clone(a),
            .ble => |*d| {
                d.local_name = try copyOptional(a, d.local_name);
                errdefer if (d.local_name) |value| a.free(value);
                d.address = try copyOptional(a, d.address);
                errdefer if (d.address) |value| a.free(value);
                d.service_data = try d.service_data.clone(a);
                errdefer d.service_data.deinit(a);
                d.manufacturer_records = try d.manufacturer_records.clone(a);
                errdefer d.manufacturer_records.deinit(a);
                d.manufacturer_data = try a.dupe(u8, d.manufacturer_data);
                errdefer a.free(d.manufacturer_data);
                d.service_uuids = try copyStrings(a, d.service_uuids);
            },
            .classic => |*d| d.service_uuids = try copyStrings(a, d.service_uuids),
            .usb => |*d| {
                d.serial_number = try copyOptional(a, d.serial_number);
                errdefer if (d.serial_number) |s| a.free(s);
                d.device_name = try copyOptional(a, d.device_name);
                errdefer if (d.device_name) |s| a.free(s);
                d.interfaces = try a.dupe(UsbInterfaceDescriptor, d.interfaces);
            },
            .serial => |*d| {
                d.path = try a.dupeZ(u8, d.path);
                errdefer a.free(d.path);
                d.serial_number = try copyOptional(a, d.serial_number);
            },
        }
        return copy;
    }

    /// Release a device returned by clone.
    pub fn deinit(self: ALLBlueDevice, a: Allocator) void {
        a.free(self.id);
        if (self.name) |s| a.free(s);
        switch (self.detail) {
            .net => |d| d.deinit(a),
            .ble => |d| {
                if (d.address) |value| a.free(value);
                if (d.local_name) |value| a.free(value);
                d.service_data.deinit(a);
                d.manufacturer_records.deinit(a);
                a.free(d.manufacturer_data);
                freeStrings(a, d.service_uuids);
            },
            .classic => |d| freeStrings(a, d.service_uuids),
            .usb => |d| {
                if (d.serial_number) |s| a.free(s);
                if (d.device_name) |s| a.free(s);
                a.free(d.interfaces);
            },
            .serial => |d| {
                a.free(d.path);
                if (d.serial_number) |s| a.free(s);
            },
        }
    }
};
