const std = @import("std");
const sdk = @import("allblue");
const t = std.testing;
const a = std.heap.page_allocator;

fn readControl(ble: sdk.BleChannel, uuid: [:0]const u8) !void {
    const bytes = try ble.readCharacteristic(a, uuid, .{});
    a.free(bytes);
}

pub fn main() !void {
    try t.expectEqual(sdk.BleAdapterState.on, try sdk.ALLBlueBle.adapterState());
    var states = try sdk.ALLBlueBle.watchAdapterState();
    defer states.deinit();
    try t.expectEqual(sdk.BleAdapterState.on, try states.next(3000));
    const devices = try sdk.devices(a, .ble, null);
    defer sdk.freeDevices(a, devices);
    var sensor: ?sdk.Device = null;
    var printer_id: ?[:0]const u8 = null;
    for (devices) |device| {
        if (std.mem.endsWith(u8, device.id, "FF")) sensor = device else printer_id = device.id;
    }
    const ad = sensor.?.detail.ble;
    try t.expectEqualStrings("Tag 17", ad.local_name.?);
    try t.expectEqualStrings(sensor.?.id, ad.address.?);
    try t.expectEqual(@as(?i16, -9), ad.tx_power_dbm);
    try t.expectEqual(@as(usize, 2), ad.manufacturer_records.len);
    try t.expectEqualSlices(u8, &.{ 0, 100 }, ad.service_data.get(0).data);

    const m = sdk.BleUuidMatch;
    const profiles = [_]sdk.BleProfileCandidate{
        .{ .service = m.exact("ff00"), .write = m.exact("ff02"), .notify = m.exact("ff01"), .flow = m.exact("ff03") },
        .{ .service = m.prefix("0000fff0-"), .write = m.pattern("0000fff1-*"), .notify = m.exact("fff2") },
    };
    var endpoint = sensor.?.toEndpoint();
    endpoint.ble.profile_candidates = &profiles;
    endpoint.ble.preferred_mtu = 247;
    endpoint.ble.inter_chunk_delay_ms = 8;
    var channel = try sdk.open(endpoint);
    defer channel.close();
    const ble = channel.asBle().?;
    const profile = try ble.profileInfo();
    try t.expect(std.mem.startsWith(u8, profile.service_uuid.slice(), "0000fff0-"));
    try t.expect(std.mem.startsWith(u8, profile.write_uuid.slice(), "0000fff1-"));
    try t.expect(std.mem.startsWith(u8, profile.notify_uuid.?.slice(), "0000fff2-"));
    try t.expect(profile.flow_uuid == null and profile.write_with_response);
    const value = try ble.readCharacteristic(a, "fff3", .{ .service_uuid = "fff0" });
    defer a.free(value);
    try t.expect(value.len == 512 and value[511] == 255);
    try t.expectError(error.InvalidArg, ble.readCharacteristic(a, "fff3", .{}));
    try t.expectError(error.NotFound, ble.readCharacteristic(a, "fff3", .{ .service_uuid = "ffff" }));
    try t.expectError(error.Unsupported, ble.readCharacteristic(a, "fff2", .{}));
    try t.expectError(error.Timeout, ble.readCharacteristic(a, "fff4", .{ .timeout_ms = 0 }));
    try readControl(ble, "fff4");
    try t.expectEqual(sdk.BleAdapterState.off, try states.next(3000));
    try readControl(ble, "fff5");
    try t.expectEqual(sdk.BleAdapterState.on, try states.next(3000));
    states.cancel();
    try t.expectError(error.Cancelled, states.next(5000));

    var changes = try ble.watchMtu();
    defer changes.deinit();
    try t.expectEqual(try ble.mtu(), try changes.next(3000));
    var payload: [42]u8 = undefined;
    for (&payload, 0..) |*b, i| b.* = @intCast(i);
    try channel.write(&payload, .default);

    var ivt = sdk.BleEndpoint{ .device_id = printer_id.?, .profile = .ivt_ff00, .write_mode = .ivt_ff03, .write_stall_timeout_ms = 100 };
    try @import("targeted.zig").verify(&channel);

    var printer = try sdk.open(.{ .ble = ivt });
    defer printer.close();
    const job = payload[0..25];
    try t.expectError(error.Timeout, printer.write(job, .default));
    try readControl(printer.asBle().?, "ff05");
    const partial = try printer.writeReport(job, .{});
    try t.expectEqual(error.Timeout, partial.failure.?);
    try t.expectEqual(@as(usize, 11), partial.confirmed_bytes);
    try readControl(printer.asBle().?, "ff04");
    try printer.write(job[partial.confirmed_bytes..], .default);
    try t.expectEqual(@as(?u32, 11), (try printer.asBle().?.mtu()).peer_limit);
    printer.close();

    ivt.ivt_fallback_on_credit_timeout = true;
    var fallback = try sdk.open(.{ .ble = ivt });
    defer fallback.close();
    try readControl(fallback.asBle().?, "ff05");
    for (job) |*b| b.* += 128;
    try fallback.write(job, .default);
}
