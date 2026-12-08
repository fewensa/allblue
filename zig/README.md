![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue Zig SDK (`allblue` & `allblue_hid`)

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Zig 0.14.1+](https://img.shields.io/badge/Zig-0.14.1%2B-f7a41d.svg)](https://github.com/fewensa/allblue/tree/main/zig)
[![Version](https://img.shields.io/badge/version-0.2.10-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Zig 0.14+)**: Explicit allocator discipline, zero-heap-allocation channel I/O, `comptime`-specialized C trampolines, and `std.io.GenericReader` / `GenericWriter` over BLE, Classic, USB, Serial, and HID.

The `zig/` package (`minimum_zig_version = "0.14.1"`) wraps **ALLBlue**'s compact zero-Tokio C11 ABI (`@cImport` isolated strictly inside `src/c.zig` and `src/hid/c.zig`) into two idiomatic Zig modules: `allblue` for byte streams and UDP datagrams and `allblue_hid` for discrete HID report devices. Channel reads, writes, watchers, and custom flow-control parsers perform zero heap allocations; only device snapshot cloning (`devices` / `freeDevices`) touches an explicit `std.mem.Allocator`.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | — | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | — | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | ✅ | — | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion.

*Cross-compiled Android NDK and Apple `XCFramework` targets link via `-Dallblue-lib-dir=<dir>`.*

## Bounded open

```zig
var channel = try allblue.ALLBlue.open(.{ .tcp = .{
    .host = "127.0.0.1",
    .port = 9100,
    .open_options = .{ .retry = .{ .max_attempts = 2, .delay_ms = 300, .timeout_ms = 8000 } },
} });
defer channel.close();
```

Use the same `open_options` field on each native endpoint. For cancellation from another thread, create an `OpenControl` with the policy, pass it in `open_options.control`, and call `cancel()` from the other thread. Release it after open and cancellation return. Pass `interactive = true` in the open options to allow a user-driven access request.

## Discovery activity

```zig
const states = try allblue.ALLBlue.watchDiscoveryState(.net);
defer states.deinit();
while (try states.next(true)) |active| showDiscovering(active);
```

The first read delivers the current state. Use `next(false)` to poll, or call `stop()` to wake a blocking read on another thread. Join the reader before `deinit()`. Use `try allblue.ALLBlue.isDiscovering(.all)` for an aggregate snapshot.

## Network channels and discovery

Open a TCP channel with `try allblue.open(.{ .tcp = .{ .host = host, .port = port } })`
or supply a `.udp` endpoint with `remote_host` and `remote_port`. Call `close()` on
the returned channel. `discoverNet(allocator, options, ctx, on_device)` takes
caller-supplied UDP probes, mDNS service types, and TCP candidates. Clone a
callback device to retain its data, then call `deinit(allocator)` on the clone.
`toEndpoint()` borrows the device's host and binding. Cancel the subscription
before releasing its callback context.

`WifiHotspot.scanAccessPoints` returns a list owned by the caller. Release it
with `WifiHotspot.freeAccessPoints`. Release a `currentNetwork` result with
`deinit(allocator)`. A `WifiHotspot.connect` session owns its network information
until `close()`, including the gateway and per-socket binding.

---

## Exported Zig Modules

| Marine Codename | Hardware Bus | Zig Module | Endpoint / Type |
| :--- | :--- | :---: | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | `allblue` | `Endpoint{ .ble = BleEndpoint{ ... } }` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | `allblue` | `Endpoint{ .classic = ClassicEndpoint{ ... } }` |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | `allblue` | `Endpoint{ .usb = UsbEndpoint{ ... } }` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | `allblue` | `Endpoint{ .serial = SerialEndpoint{ ... } }` |
| **Dolphin** | **Net** | `allblue` | `.tcp` and `.udp` endpoints for Ethernet and Wi-Fi |
| **Anglerfish** *(HID)* | **HID** *(Discrete Reports)* | `allblue_hid` | `ALLBlueHidDevice` (`ALLBlueHidInfo`, `InputReport`) |

---

## Installation & `build.zig` Setup

### 1. Add Dependency (`zig fetch` / `build.zig.zon`)

Fetch a tagged release archive or point `.path` at `zig/` inside an ALLBlue checkout:

```sh
zig fetch --save https://github.com/fewensa/allblue/archive/refs/tags/v0.2.10.tar.gz
```

Or in `build.zig.zon` next to a local checkout / extracted archive:

```zig
.dependencies = .{
    .allblue = .{
        .path = "../allblue/zig",
    },
},
```

### 2. Import `allblue` and `allblue_hid` in `build.zig`

```zig
const allblue_dep = b.dependency("allblue", .{
    .target = target,
    .optimize = optimize,
    // Optional overrides:
    // .@"allblue-lib-dir" = "/opt/allblue/lib",
    // .@"build-from-source" = true,
});

exe.root_module.addImport("allblue", allblue_dep.module("allblue"));
exe.root_module.addImport("allblue_hid", allblue_dep.module("allblue_hid"));
```

### Build Options & Prebuilt Native Archive Coverage

| `zig build` Flag | Environment Equivalent | Behavior |
| :--- | :--- | :--- |
| `-Dallblue-lib-dir=<dir>` | `ALLBLUE_LIB_DIR` | Links `liballblue` / `liballblue_hid` (or MSVC `*.dll.lib`) from `<dir>` and headers from `<dir>/../include` (required when cross-compiling). |
| `-Dbuild-from-source=true` | `ALLBLUE_BUILD_FROM_SOURCE=1` | Compiles `allblue-ffi` and `allblue-hid-ffi` for the host via Cargo (`--profile release-ffi`). |
| *(default)* | `ALLBLUE_CACHE_DIR` / `ALLBLUE_MIRROR_URL` / `ALLBLUE_OFFLINE=1` | Resolves and SHA-256 verifies the pinned release archive from `build.zig.zon` (`linux-{x86_64-gnu,aarch64-gnu,armv7-gnueabihf}`, `macos-universal`, `windows-{x86_64,aarch64,i686}`). |

---

## Architecture & Broadcast-Tee Data Flow

```mermaid
flowchart LR
    HW["allblue.Endpoint<br/>.ble · .classic · .usb · .serial · .tcp · .udp"]
    TEE(("Native<br/>Broadcast-Tee"))
    TA["Track A · Zero-Alloc comptime Callbacks<br/>ch.watch(&ctx, Fn) -> WatchSubscription<br/>ch.watchState(&ctx, Fn) -> WatchSubscription"]
    TB["Track B · Caller-Buffer Pull Reads<br/>ch.read / readExact / tryRead / reader()<br/>ch.clearReadBuffer() leaves Track A intact"]
    TX["WriteMode & writer()<br/>.default (0) · .single_packet (1) · .chunked (2)<br/>.ivt_ff03 (3) · .custom_flow (1000)"]

    HW -- "Inbound RX" --> TEE
    TEE --> PACKETS["Packet boundaries · watchPackets"]
    TEE --> TA
    TEE --> TB
    TX -- "ch.write(bytes, mode)" --> HW
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. It reports the concrete transports available in the linked library on this OS.

```zig
const available = allblue.supportedTransports();
const show_usb = allblue.supportsTransport(.usb);
```

## Quick Start

### Discovery, `Channel`, `reader()` / `writer()`, and `CustomFlowConfig`

```zig
const std = @import("std");
const allblue = @import("allblue");

const WatchStats = struct {
    rx_bytes: std.atomic.Value(usize) = std.atomic.Value(usize).init(0),

    fn onData(self: *WatchStats, chunk: []const u8) void {
        _ = self.rx_bytes.fetchAdd(chunk.len, .monotonic);
    }
};

const FlowState = struct {
    packets: usize = 0,

    fn parse(self: *FlowState, pkt: []const u8) allblue.FlowDecision {
        self.packets += 1;
        if (pkt.len >= 4 and pkt[0] == 0xA5) {
            return .{
                .credit_delta = @intCast(pkt[1]),
                .new_mtu = std.mem.readInt(u16, pkt[2..4], .little),
            };
        }
        return .{};
    }
};

fn isTargetUsb(dev: allblue.ALLBlueDevice) bool {
    return switch (dev.detail) {
        .usb => |u| u.vid == 0x0FE6,
        else => false,
    };
}

pub fn runDemo(allocator: std.mem.Allocator, payload: []const u8) !void {
    // 1. Explicit-allocator device snapshot + `freeDevices` cleanup
    const usb_list = try allblue.devices(allocator, .usb, isTargetUsb);
    defer allblue.freeDevices(allocator, usb_list);

    if (usb_list.len > 0) {
        var usb_ch = try allblue.open(usb_list[0].toEndpoint());
        defer usb_ch.close();
        try usb_ch.write(payload, .default);
    }

    // 2. Serial UART with `std.io.GenericWriter` (`writer()`) and `GenericReader` (`reader()`)
    var serial_ch = try allblue.open(.{ .serial = .{
        .path = "/dev/ttyUSB0",
        .baud_rate = 115_200,
        .data_bits = 8,
        .parity = .none,
        .stop_bits = 1,
        .flow_control = .rts_cts,
    } });
    defer serial_ch.close();

    serial_ch.read_timeout_ms = 2000;
    try serial_ch.clearReadBuffer();
    try serial_ch.writer().print("AT+VER?\r\n", .{});

    var line_buf: [128]u8 = undefined;
    const reply = try serial_ch.reader().readUntilDelimiterOrEof(&line_buf, '\n');
    _ = reply;

    // 3. BLE with zero-heap `comptime` CustomFlowConfig and Track A `watch`
    var flow_state = FlowState{};
    const flow_cfg = allblue.CustomFlowConfig.init(&flow_state, 4, 180, FlowState.parse);

    var ble_ch = try allblue.open(.{ .ble = .{
        .device_id = "AA:BB:CC:DD:EE:FF",
        .profile = .custom,
        .service_uuid = "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
        .write_uuid = "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
        .notify_uuid = "6e400003-b5a3-f393-e0a9-e50e24dcca9e",
        .flow_uuid = "6e400004-b5a3-f393-e0a9-e50e24dcca9e",
        .write_with_response = .without_response,
        .write_mode = .custom_flow,
        .custom_flow = &flow_cfg,
    } });
    defer ble_ch.close();

    var stats = WatchStats{};
    var sub = try ble_ch.watch(&stats, WatchStats.onData);
    defer sub.cancel();

    try ble_ch.write(payload, .custom_flow);
}
```

### Standalone Discrete HID Reports (`@import("allblue_hid")`)

```zig
const std = @import("std");
const hid = @import("allblue_hid");

fn matchScanner(info: hid.ALLBlueHidInfo) bool {
    return info.vid == 0x05E0 and info.usage_page == 0xFF00;
}

const ReportTap = struct {
    seen: usize = 0,
    fn onReport(self: *ReportTap, report_id: u8, bytes: []const u8) void {
        _ = report_id;
        self.seen += bytes.len;
    }
};

pub fn runHidDemo(allocator: std.mem.Allocator) !void {
    const infos = try hid.ALLBlueHidDevice.devices(allocator, matchScanner);
    defer hid.ALLBlueHidDevice.freeDevices(allocator, infos);
    if (infos.len == 0) return;

    var dev = try hid.ALLBlueHidDevice.open(infos[0]);
    defer dev.close();

    var tap = ReportTap{};
    var watch_sub = try dev.watchInputReports(&tap, ReportTap.onReport);
    defer watch_sub.cancel();

    try dev.clearReadBuffer();
    try dev.sendFeatureReport(0x02, &.{ 0x01, 0x05, 0x00, 0x00 });
    var feat_buf: [64]u8 = undefined;
    const feat_len = try dev.getFeatureReport(0x02, &feat_buf);
    _ = feat_len;

    _ = try dev.writeOutputReport(0x01, &.{ 0xA0, 0x01, 0x00 });
    var in_buf: [64]u8 = undefined;
    const report = try dev.readInputReport(&in_buf, 2000);
    const payload = in_buf[0..report.len];
    _ = payload;
}
```

Use `writeReport` to retain progress for one HID output report. A separate
thread can call `dev.cancelWrites()` to cancel output writes already admitted
on this device. Input, feature and later output reports remain independent.

```zig
const result = try dev.writeReport(0x01, payload, .{});
std.debug.print("{s}: {d} payload bytes at {s}\n", .{
    @tagName(result.outcome), result.confirmed_bytes, @tagName(result.confirmation),
});
```

Counts exclude the report ID and platform padding. A null
`submitted_unknown_bytes` means the backend cannot measure the submitted
count. For hosts that observe whole-report submission, pass `on_submitted`
and `context` in the write options. Both are borrowed through the call.

---

## API Reference Overview

### `allblue` Root Exports (`src/root.zig`)

- **Global Entrypoints** (exposed both at root `allblue.*` and `allblue.ALLBlue.*`):
  - `open(ep: Endpoint) Error!Channel`
  - `devices(a: Allocator, transport: Transport, filter: ?*const fn (ALLBlueDevice) bool) (Allocator.Error || Error)![]ALLBlueDevice`
  - `freeDevices(a: Allocator, list: []ALLBlueDevice) void`
  - `discover(transport: Transport, ctx: anytype, comptime filter: ?fn (@TypeOf(ctx), ALLBlueDevice) bool, comptime on_device: fn (@TypeOf(ctx), ALLBlueDevice) void) Error!DiscoverSubscription`
- **`Channel` (`ALLBlueChannel` alias)**:
  - Configurable fields: `read_timeout_ms: u32 = 2000`, `default_write_mode: WriteMode = .default` (used by `reader()` / `writer()`).
  - 11 Unified Methods: `state()`, `maxPacketSize()`, `write(bytes, mode)`, `read(buf, timeout_ms)`, `readExact(buf, timeout_ms)`, `tryRead(buf)`, `clearReadBuffer()`, `watch(ctx, cb)`, `watchState(ctx, cb)`, `setCustomFlow(flow)`, `close()`.
  - Standard I/O Adapters: `reader() -> std.io.GenericReader(*Channel, Error || error{TimedOut}, ...)` (maps `error.Disconnected` to `0` EOF and `error.Timeout` to `error.TimedOut`) and `writer() -> std.io.GenericWriter(*Channel, Error, ...)`.
- **Errors (`allblue.Error`)**: `error{ InvalidArg, NotFound, Permission, Timeout, Disconnected, PacketTooBig, Unsupported, Busy, Io, Internal }`, plus thread-local diagnostic `allblue.lastErrorMessage() []const u8`.

### `allblue_hid` Root Exports (`src/hid/root.zig`)

- `ALLBlueHidDevice`: `devices(a, filter)`, `freeDevices(a, list)`, `discover(ctx, filter, on_device)`, `open(info)`, `writeOutputReport(report_id, bytes) Error!usize`, `readInputReport(buf, timeout_ms) Error!InputReport`, `clearReadBuffer()`, `sendFeatureReport(report_id, bytes)`, `getFeatureReport(report_id, buf) Error!usize`, `watchInputReports(ctx, cb) Error!HidWatchSubscription`, `close()`.
- Diagnostics: `hid.Error` and `hid.lastErrorMessage() []const u8`.

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

Open an externally managed connection with a `CustomDriver` callback table.

```zig
var channel = try allblue.open(.{ .custom = .{ .driver = driver } });
defer channel.close();
const report = try channel.writeReport(command, .{});
```

The driver context must outlive the channel and pending operations. Its
`attach` receives a distinct sink. Retain the sink before asynchronous use,
and release it after the last callback. `detach` runs even on partial attach.
The default borrowed connection stays open. Use `.ownership = .transferred`
and a close callback to transfer ownership immediately before attach.
Datagram drivers set `.framing = .datagram` and push one complete packet per
call. Stream drivers push ordered chunks. Late pushes on a retained, detached
sink are ignored. [Driver example and ownership tests](tests/custom.zig)

An externally managed GATT driver sets its optional `.gatt` callback table.
Its channel exposes the same `asBle()` operations, including single-value
reads and the resolved profile. The driver opts into MTU observation with
`.observes_mtu`. An ordinary byte driver leaves `.gatt` null.

An application adapter may wait for its per-write last-packet `sendDone` before
returning the packet result. Call `writeContext.submitted()` when submission
is observable. A device application acknowledgement requires its own response.

Inspect `outcome` for success, failure or cancellation. A backend can report an
unknown submitted count as `null`. An OS or peer acknowledgement does not
confirm application processing. Call `cancelWrites()` on the same channel from
another thread.

```zig
const report = try channel.writeReport(payload, .{ .on_submitted = submitted, .context = ctx });
std.log.info("{s} bytes={d} confirmation={s}", .{
    @tagName(report.outcome), report.confirmed_bytes, @tagName(report.confirmation),
});
```

Use the same channel in the state callback to inspect its first terminal cause.
The channel retains this reason after close.

```zig
fn onState(channel: *allblue.Channel, state: allblue.ConnectionState) void {
    if (state == .disconnected) {
        const reason = channel.disconnectReason() catch return;
        if (reason) |detail| std.log.info("Disconnected: {s}", .{@tagName(detail.kind)});
    }
}
```

Set `ble_target` on a write report to select its characteristic and response
mode. Use the resulting confirmed prefix and unsubmitted count when cancelling
a chunked transfer.

```zig
const report = try channel.writeReport(payload, .{
    .ble_target = .{ .characteristic_uuid = "fff6", .with_response = false },
    .mode = .chunked,
});
```

Use `ALLBlueBle.adapterState()` for passive readiness or
`ALLBlueBle.watchAdapterState()` to observe it. Open an ordered profile through
the ordinary facade and use the channel's optional BLE capability.

```zig
var channel = try allblue.open(.{ .ble = .{
    .device_id = device.id, .preferred_mtu = 247, .write_stall_timeout_ms = 3000,
    .inter_chunk_delay_ms = 8, .profile_candidates = &.{
        .{ .service = allblue.BleUuidMatch.prefix("0000fff0-"), .write = allblue.BleUuidMatch.exact("fff1") },
    },
} });
defer channel.close();
if (channel.asBle()) |ble| {
    const profile = try ble.profileInfo();
    const status = try ble.readCharacteristic(allocator, status_uuid, .{});
    defer allocator.free(status);
    std.log.info("write UUID: {s}", .{profile.write_uuid.slice()});
    var limits = try ble.watchMtu();
    defer limits.deinit();
    const initial = try limits.next(2000);
    std.log.info("effective payload: {?d}", .{initial.effective_payload});
}
```

The BLE capability borrows the channel. Both observers support cross-thread
cancellation. Pacing defaults to zero and IVT fallback defaults to false.
[Provider test](../tests/ble-dotnet-zig/README.md)

A BLE snapshot owns its advertisement records until `freeDevices`. In live
discovery callbacks, clone the device to retain the records after return.

```zig
const devices = try allblue.devices(allocator, .ble, null);
defer allblue.freeDevices(allocator, devices);
for (devices) |device| {
    const ad = device.detail.ble;
    for (0..ad.manufacturer_records.len) |i| {
        const frame = ad.manufacturer_records.get(i);
        std.debug.print("{s} company={x} bytes={any}\n", .{ device.id, frame.company_id, frame.data });
    }
}
```

`local_name`, `address` and `tx_power_dbm` are optional. Use
`service_data.get(i)` to read each service UUID and its bytes.

For an open TCP channel, `const info = try channel.netInfo();` returns the
observed `local` and `remote` endpoints as optional owned `std.net.Address`
values. Keep that value to read it after closing the channel. Calling the
method on UDP returns `error.Unsupported`, and after close it returns
`error.Disconnected`.

A HID arrival subscription exposes `try subscription.checkStatus()` to retrieve a terminal provider error before cancelling the subscription.

### Bounded HID open

```zig
var device = try hid.ALLBlueHidDevice.openWithRetry(info, .{
    .max_attempts = 2, .delay_ms = 100, .timeout_ms = 2000,
});
defer device.close();
```

The timeout covers device lookup, attempts, and delays. Use `openWithControl`
with a standalone `hid.OpenControl` to cancel from another thread. Release the
control once all calls that borrow it return. `open(info)` makes one attempt.

### HID discovery activity

The standalone HID watcher supports blocking and polling reads. Stop it to wake a reader and release it after the reader returns.

```zig
const hid = @import("allblue_hid");
const watcher = try hid.ALLBlueHidDevice.watchDiscoveryState();
defer watcher.deinit();
const initial = (try watcher.next(true)).?;
```

### Classic accessory preparation

`ALLBlueClassic.watchAccessories()` reports ExternalAccessory attach and detach events on macOS or iOS. The package's pinned Apple archive targets macOS. On an iOS host with a matching native build, call `showAccessoryPicker` on a worker thread while the app UI loop runs. The native picker returns `error.Unsupported` on non-iOS hosts. Hosts without ExternalAccessory also return it for the watcher.

```zig
const watcher = try sdk.ALLBlueClassic.watchAccessories();
defer watcher.deinit();
defer watcher.stop();
// A reader can consume watcher.next(allocator, true). Deinit each event,
// then join the reader after stop and before freeing the watcher.
try sdk.ALLBlueClassic.showAccessoryPicker(60_000);
const devices = try sdk.ALLBlue.devices(allocator, .classic, null);
defer sdk.ALLBlue.freeDevices(allocator, devices);
for (devices) |device| {
    if (!std.mem.eql(u8, device.id, selected_id)) continue;
    var channel = try sdk.ALLBlue.open(.{ .classic = .{
        .device_id = device.id,
        .mfi_protocol = declared_protocol,
    } });
    defer channel.close();
    try channel.write(payload, .default);
    break;
}
```

Declare the protocol in `UISupportedExternalAccessoryProtocols`. Configure a direct Classic server channel using `rfcomm_channel`.

### Check and request access

```zig
const request: sdk.AccessRequest = .{ .open = endpoint };
const passive = try sdk.ALLBlue.accessStatus(request);
defer passive.deinit();
showStatus(passive.status);

// In the user's Authorize action.
const prepared = try sdk.ALLBlue.requestAccess(request);
defer prepared.deinit();
if (prepared.status == .ready) {
    if (prepared.endpoint) |target| {
        var channel = try sdk.ALLBlue.openWithOptions(target, .{ .interactive = false });
        defer channel.close();
        try channel.write(payload, .default);
    }
}
```

Use `.{ .discover = transport }` or `.{ .select = template }` for scan access and first-device selection. For `.requires_operation`, enable interaction on the intended operation with `openWithOptions` or `discoverWithOptions`. Keep the access result alive while using its resolved endpoint.

### Scoped Classic pairing

On BlueZ, WinRT and macOS IOBluetooth, attach a handler to the interactive
Classic `.pair` request. Android bonding and Apple MFi use system prompts or
the accessory picker. A managed handler yields `.unsupported` on those hosts.

```zig
fn answer(context: ?*anyopaque, prompt: sdk.PairingPrompt) sdk.Error!sdk.PairingReply {
    const ui: *PairingUi = @ptrCast(@alignCast(context orelse return error.InvalidArg));
    return switch (prompt.kind) {
        .request_pin => if (ui.requestPin(prompt.device_id)) |pin| .{ .pin = pin } else .cancel,
        .confirm => if (ui.confirm(prompt.device_id, prompt.passkey)) .accept else .reject,
        .display_pin => blk: {
            ui.showPin(prompt.device_id, prompt.display_pin);
            break :blk .accept;
        },
    };
}

const request: sdk.AccessRequest = .{ .pair = .{ .device_id = selected_id } };
const status = try sdk.ALLBlue.accessStatus(request);
defer status.deinit();
ui.showStatus(status.status);

// In the user's Pair action.
const paired = try sdk.ALLBlue.requestAccessWithOptions(request, .{
    .pairing = .{ .handler = answer, .context = &ui, .timeout_ms = 30_000 },
});
defer paired.deinit();
if (paired.status == .ready) {
    var channel = try sdk.ALLBlue.openWithOptions(paired.endpoint.?, .{ .interactive = false });
    defer channel.close();
    try channel.write(payload, .default);
}
```

The synchronous handler runs on the caller's thread, and the native operation
runs on a worker. Prompt strings are borrowed until the handler returns. Keep
any returned PIN buffer alive through its submission. A native timeout or
`PairingControl.cancel()` terminates the operation even while a handler is
running. The synchronous API returns after the handler has finished, and
discards its late response.

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
