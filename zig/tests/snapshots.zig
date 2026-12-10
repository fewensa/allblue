const std = @import("std");
const sdk = @import("allblue");
const hid = @import("allblue_hid");
const c = sdk.c;
const h = hid.c;
const t = std.testing;

const uuids = [_][*c]const u8{ "service-a", "service-b" };
const manufacturer = [_]u8{ 0, 0x8a };
var devices = [_]c.allblue_device_t{
    .{ .transport = c.ALLBLUE_TRANSPORT_BLE, .id = "ble", .name = "radio\x00padding", .manufacturer_data = &manufacturer, .manufacturer_data_len = manufacturer.len, .service_uuids = &uuids, .service_uuids_len = uuids.len },
    .{ .transport = c.ALLBLUE_TRANSPORT_CLASSIC, .id = "classic", .paired = 1, .service_uuids = &uuids, .service_uuids_len = uuids.len },
    .{ .transport = c.ALLBLUE_TRANSPORT_USB, .id = "usb", .path = "/dev/bus/usb/001/004", .vid = 2, .pid = 3, .serial_number = "unit-a\x00\x00", .interface_number = 4 },
    .{ .transport = c.ALLBLUE_TRANSPORT_SERIAL, .id = "serial", .path = "/dev/example", .serial_number = "unit-b" },
};
var hid_devices = [_]h.allblue_hid_info_t{
    .{ .id = "first", .path = "path-a", .serial_number = "serial-a", .manufacturer = "maker\x00padding", .product = "product-a" },
    .{ .id = "second", .path = "path-b", .product = "product-b" },
};

var core_frees: usize = 0;
var hid_frees: usize = 0;
var core_stops: usize = 0;
var hid_stops: usize = 0;

export fn allblue_devices(_: i32, filter: c.allblue_device_filter_fn, ctx: ?*anyopaque, list: [*c][*c]c.allblue_device_t, count: [*c]usize) c.allblue_status_t {
    var matched: usize = 0;
    for (&devices) |*d| if (filter == null or filter.?(d, ctx) != 0) {
        matched += 1;
    };
    if (matched == 0) {
        list.* = null;
        count.* = 0;
        return c.ALLBLUE_OK;
    }
    if (matched != devices.len) return c.ALLBLUE_ERR_INTERNAL;
    list.* = &devices;
    count.* = devices.len;
    return c.ALLBLUE_OK;
}

export fn allblue_devices_free(list: [*c]c.allblue_device_t, count: usize) void {
    std.debug.assert((list == null and count == 0) or (list == &devices[0] and count == devices.len));
    core_frees += 1;
}

export fn allblue_hid_devices(filter: h.allblue_hid_filter_fn, ctx: ?*anyopaque, list: [*c][*c]h.allblue_hid_info_t, count: [*c]usize) i32 {
    var matched: usize = 0;
    for (&hid_devices) |*d| if (filter == null or filter.?(d, ctx) != 0) {
        matched += 1;
    };
    if (matched == 0) {
        list.* = null;
        count.* = 0;
        return h.ALLBLUE_HID_OK;
    }
    if (matched != hid_devices.len) return h.ALLBLUE_HID_ERR_INTERNAL;
    list.* = &hid_devices;
    count.* = hid_devices.len;
    return h.ALLBLUE_HID_OK;
}

export fn allblue_hid_devices_free(list: [*c]h.allblue_hid_info_t, count: usize) void {
    std.debug.assert((list == null and count == 0) or (list == &hid_devices[0] and count == hid_devices.len));
    hid_frees += 1;
}

fn accept(d: sdk.ALLBlueDevice) bool {
    return d.id.len > 0;
}
fn acceptHid(d: hid.ALLBlueHidInfo) bool {
    return d.id.len > 0;
}
fn rejectAll(_: sdk.ALLBlueDevice) bool {
    return false;
}
fn rejectAllHid(_: hid.ALLBlueHidInfo) bool {
    return false;
}

fn coreSnapshot(a: std.mem.Allocator) !void {
    const before = core_frees;
    defer std.debug.assert(core_frees == before + 1);
    const list = try sdk.devices(a, .all, accept);
    defer sdk.freeDevices(a, list);
    try t.expectEqual(@as(usize, 4), list.len);
    const ble = list[0].detail.ble;
    try t.expect(list[0].name.?.ptr != devices[0].name);
    try t.expectEqualStrings("radio", list[0].name.?);
    try t.expectEqualStrings("ble", list[0].toEndpoint().ble.device_id);
    try t.expectEqualStrings("Tag 17", ble.local_name.?);
    try t.expect(ble.address == null);
    try t.expectEqual(@as(i16, -9), ble.tx_power_dbm.?);
    try t.expectEqual(@as(usize, 3), ble.manufacturer_records.len);
    try t.expectEqual(@as(u16, 76), ble.manufacturer_records.get(0).company_id);
    try t.expectEqual(@as(u16, 4660), ble.manufacturer_records.get(1).company_id);
    try t.expectEqual(@as(u16, 76), ble.manufacturer_records.get(2).company_id);
    try t.expectEqualSlices(u8, &.{ 16, 0 }, ble.manufacturer_records.get(2).data);
    try t.expectEqualStrings("180f", ble.service_data.get(0).uuid);
    try t.expectEqualSlices(u8, &.{ 0, 100 }, ble.service_data.get(0).data);
    try t.expect(ble.manufacturer_data.ptr != devices[0].manufacturer_data);
    try t.expectEqualSlices(u8, &manufacturer, ble.manufacturer_data);
    try t.expect(ble.service_uuids[1] != uuids[1]);
    try t.expectEqualStrings("service-b", std.mem.span(ble.service_uuids[1]));
    try t.expect(list[1].detail.classic.paired);
    try t.expectEqualStrings("classic", list[1].toEndpoint().classic.device_id);
    const usb = list[2].toEndpoint().usb;
    try t.expectEqualStrings("usb", usb.device_id.?);
    try t.expectEqual(@as(i32, 4), usb.interface_number);
    try t.expectEqualStrings("unit-a", usb.serial_number.?);
    const serial = list[3].toEndpoint().serial;
    try t.expect(serial.path.ptr != devices[3].path);
    try t.expectEqualStrings("/dev/example", serial.path);
}

fn hidSnapshot(a: std.mem.Allocator) !void {
    const before = hid_frees;
    defer std.debug.assert(hid_frees == before + 1);
    const list = try hid.ALLBlueHidDevice.devices(a, acceptHid);
    defer hid.ALLBlueHidDevice.freeDevices(a, list);
    try t.expectEqual(@as(usize, 2), list.len);
    try t.expect(list[0].id.ptr != hid_devices[0].id);
    try t.expect(list[0].path.?.ptr != hid_devices[0].path);
    try t.expectEqualStrings("serial-a", list[0].serial_number.?);
    try t.expectEqualStrings("maker", list[0].manufacturer.?);
    try t.expectEqualStrings("product-b", list[1].product.?);
    try t.expect(list[1].serial_number == null);
}

test "core devices frees native results and rolls back every allocation failure" {
    try t.checkAllAllocationFailures(t.allocator, coreSnapshot, .{});
}
test "HID devices frees native results and rolls back every allocation failure" {
    try t.checkAllAllocationFailures(t.allocator, hidSnapshot, .{});
}
test "empty filtered core and HID snapshots return zero-length slices cleanly" {
    const core_before = core_frees;
    const empty_core = try sdk.devices(t.allocator, .all, rejectAll);
    defer sdk.freeDevices(t.allocator, empty_core);
    try t.expectEqual(@as(usize, 0), empty_core.len);
    try t.expectEqual(core_before + 1, core_frees);

    const hid_before = hid_frees;
    const empty_hid = try hid.ALLBlueHidDevice.devices(t.allocator, rejectAllHid);
    defer hid.ALLBlueHidDevice.freeDevices(t.allocator, empty_hid);
    try t.expectEqual(@as(usize, 0), empty_hid.len);
    try t.expectEqual(hid_before + 1, hid_frees);
}

var discover_token: usize = 0;
var option_calls: usize = 0;
var last_interactive: u8 = 0;

export fn allblue_discover(_: i32, filter: c.allblue_device_filter_fn, found: c.allblue_discover_fn, ctx: ?*anyopaque, out: *?*c.allblue_discoverer_t) c.allblue_status_t {
    for (&devices) |*d| if (filter == null or filter.?(d, ctx) != 0) {
        found.?(d, ctx);
    };
    out.* = @ptrCast(&discover_token);
    return c.ALLBLUE_OK;
}
export fn allblue_discover_with_options(transport: i32, interactive: u8, filter: c.allblue_device_filter_fn, found: c.allblue_discover_fn, ctx: ?*anyopaque, out: *?*c.allblue_discoverer_t) c.allblue_status_t {
    option_calls += 1;
    last_interactive = interactive;
    return allblue_discover(transport, filter, found, ctx, out);
}
export fn allblue_discover_stop(_: ?*c.allblue_discoverer_t) void {
    core_stops += 1;
}

export fn allblue_hid_discover(filter: h.allblue_hid_filter_fn, found: h.allblue_hid_discover_fn, ctx: ?*anyopaque, out: *?*h.allblue_hid_discoverer_t) i32 {
    for (&hid_devices) |*d| if (filter == null or filter.?(d, ctx) != 0) {
        found.?(d, ctx);
    };
    out.* = @ptrCast(&discover_token);
    return h.ALLBLUE_HID_OK;
}
export fn allblue_hid_discover_stop(_: ?*h.allblue_hid_discoverer_t) void {
    hid_stops += 1;
}

const Counter = struct {
    n: usize = 0,
    fn usb(_: *Counter, d: sdk.ALLBlueDevice) bool {
        return d.transport == .usb;
    }
    fn found(self: *Counter, _: sdk.ALLBlueDevice) void {
        self.n += 1;
    }
    fn named(_: *Counter, d: hid.ALLBlueHidInfo) bool {
        return d.manufacturer != null;
    }
    fn foundHid(self: *Counter, _: hid.ALLBlueHidInfo) void {
        self.n += 1;
    }
};

test "discovery filters receive borrowed devices and each stop is idempotent" {
    var counter = Counter{};
    var usb = try sdk.discover(.all, &counter, Counter.usb, Counter.found);
    usb.cancel();
    usb.cancel();
    try t.expectEqual(@as(usize, 1), counter.n);
    var all = try sdk.discover(.all, &counter, null, Counter.found);
    all.cancel();
    try t.expectEqual(@as(usize, 5), counter.n);
    try t.expectEqual(@as(usize, 2), core_stops);
    var reports = try hid.ALLBlueHidDevice.discover(&counter, Counter.named, Counter.foundHid);
    reports.cancel();
    reports.cancel();
    try t.expectEqual(@as(usize, 6), counter.n);
    try t.expectEqual(@as(usize, 1), hid_stops);
}

test "explicit discovery options forward interaction and preserve callbacks" {
    var counter = Counter{};
    const before = option_calls;
    for ([_]bool{ false, true }) |interactive| {
        var discovery = try sdk.discoverWithOptions(.all, .{ .interactive = interactive }, &counter, Counter.usb, Counter.found);
        defer discovery.cancel();
        try t.expectEqual(@as(u8, @intFromBool(interactive)), last_interactive);
    }
    try t.expectEqual(before + 2, option_calls);
    try t.expectEqual(@as(usize, 2), counter.n);
}

test {
    _ = @import("hotspot.zig");
}

export fn allblue_device_ble_advertisement(_: *const c.allblue_device_t, out: *c.allblue_ble_advertisement_t) c.allblue_status_t {
    out.* = .{ .metadata = .{ .local_name = "Tag 17\x00\x00", .has_tx_power_level = 1, .tx_power_level = -9, .service_data_count = 1 }, .manufacturer_record_count = 3 };
    return c.ALLBLUE_OK;
}

export fn allblue_device_ble_manufacturer_record(_: *const c.allblue_device_t, i: usize, out: *c.allblue_ble_manufacturer_record_t) c.allblue_status_t {
    const ids = [_]u16{ 76, 4660, 76 };
    const frames = [_][]const u8{ &.{ 2, 21, 0, 255 }, &.{ 0, 128 }, &.{ 16, 0 } };
    if (i >= ids.len) return c.ALLBLUE_ERR_INVALID_ARG;
    out.* = .{ .company_id = ids[i], .data = frames[i].ptr, .data_len = frames[i].len };
    return c.ALLBLUE_OK;
}

export fn allblue_device_ble_service_data(_: *const c.allblue_device_t, i: usize, out: *c.allblue_ble_service_data_t) c.allblue_status_t {
    if (i != 0) return c.ALLBLUE_ERR_INVALID_ARG;
    out.* = .{ .uuid = "180f", .uuid_len = 4, .data = &[_]u8{ 0, 100 }, .data_len = 2 };
    return c.ALLBLUE_OK;
}

const usb_ifaces = [_]c.allblue_usb_interface_t{.{ .number = 4, .class_code = 7 }};
export fn allblue_device_usb_interfaces(_: *const c.allblue_device_t, out: [*c][*c]const c.allblue_usb_interface_t, count: [*c]usize) c.allblue_status_t {
    out.* = &usb_ifaces;
    count.* = usb_ifaces.len;
    return c.ALLBLUE_OK;
}
