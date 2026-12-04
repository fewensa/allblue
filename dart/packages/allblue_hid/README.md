![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_hid

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.2.0-0a7ea4.svg)](https://pub.dev/packages/allblue_hid)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

> **ALLBlue Marine Codename — Anglerfish (Standalone Discrete HID Reports & WebHID)**: Flashes discrete framed `[Report ID + Payload]` `Output`, `Input`, and `Feature` reports across Windows, macOS, Linux, Android, and Flutter Web (`navigator.hid`) with zero dependency on `allblue_core`.

`allblue_hid` is the standalone Human Interface Device (HID) sibling package in the ALLBlue family. Unlike continuous byte streams (BLE UART, Classic SPP, USB Bulk, Serial), HID hardware exchanges **discrete packet-bounded reports** tied to a `reportId` (`0` for unnumbered reports, `1..255` for numbered reports). `allblue_hid` isolates discrete reports in a self-contained pure-Dart + Flutter Web package backed by compact `liballblue_hid` Native Assets on native platforms and `dart:js_interop` WebHID in the browser.

---

## Bounded WebHID open

```dart
final handle = await ALLBlueHidDevice.open(info, retry: const HidOpenRetry(
  maxAttempts: 2, delay: Duration(milliseconds: 300), timeout: Duration(seconds: 8),
));
try {
  // Read or write reports on handle.
} finally {
  await handle.close();
}
```

The same options apply to `openPath`. Supply a `HidOpenCancelToken` to cancel
a pending acquisition. The default makes one attempt on the selected device.

## HID discovery activity

```dart
final state = ALLBlueHidDevice.watchDiscoveryState().listen(print);
try {
  final searching = await ALLBlueHidDevice.isDiscovering();
  print(searching);
} finally {
  await state.cancel();
}
```

The observer emits the current Boolean before subsequent changes. Overlapping
searches share the native hotplug monitor or the browser's HID connect listener until the last cancellation. A device snapshot leaves discovery state unchanged.

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **HID** *(Discrete HID reports / WebHID)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |

---

## Why `allblue_hid` Is Standalone

- **Zero `allblue_core` or `flutter` SDK Dependency**: Depends solely on `ffi`, `hooks`, `code_assets`, and `meta` — usable in pure `dart run` / `dart compile exe` CLIs, Flutter mobile/desktop apps, and Flutter Web (zero WASM asset required; WebHID runs directly over `dart:js_interop`).
- **Normalized `reportId` Framing Everywhere**: Callers always pass `reportId` (`0..255`) separately from `Uint8List` payload bytes. Platform quirks — such as Windows `HidD` mandatory `0x00` report-buffer prefixes, macOS `IOHIDDeviceSetReport` numbering differences, and WebHID `receiveFeatureReport` leading report-ID bytes — are normalized automatically.
- **Discrete-Report Broadcast-Tee**: Inbound `HidInputReport` frames are fanned out to independent **Track A** `watchInputReports()` streams and a bounded **Track B** `readInputReport()` report queue (`256` reports, `DropOldest` overflow) without ever merging or splitting report boundaries.

```sh
flutter pub add allblue_hid
# Pure Dart CLI / desktop tool:
dart pub add allblue_hid
```

---

## Architecture & Discrete Report Flow

```text
                       package:allblue_hid/allblue_hid.dart
                                        |
              +-------------------------+-------------------------+
              | Native (dart:ffi)                                 | Browser (dart:js_interop)
              v                                                   v
  Worker Isolate + HidDoorbell                        WebALLBlueHidRuntime -> navigator.hid
  hook/build.dart -> liballblue_hid                   (zero WASM download required!)
  (Win32 HidD | IOHIDManager | hidraw | Android)      (WebALLBlueHidDevice)
              |                                                   |
              +-------------------------+-------------------------+
                                        v
                   ALLBlueHidDevice (reportId: 0..255 | payload)
                                        |
  Inbound Input Reports ---> [ Report Broadcast-Tee ] ---> Track A: watchInputReports()
                                        |                  (Stream<HidInputReport>; zero stealing)
                                        |
                                        +----------------> Track B: readInputReport()
                                                           (256-report queue; clearReadBuffer())

  Outbound / Control    <--- writeOutputReport(reportId, payload)
                        <--- sendFeatureReport(reportId, payload) / getFeatureReport(reportId)
```

---

## Quick Start

```dart
import 'dart:typed_data';
import 'package:allblue_hid/allblue_hid.dart';

Future<void> interactWithVendorHid() async {
  // 1. Filter attached USB / Bluetooth / BLE HOGP HID devices by VID & Usage Page
  final devices = await ALLBlueHidDevice.devices(
    filter: (info) => info.vid == 0x1209 && info.usagePage == 0xFF00,
  );

  // Or stream live HID hotplug arrivals (canceling `.first` stops OS hotplug listener)
  final target = devices.isNotEmpty
      ? devices.first
      : await ALLBlueHidDevice.discover(
          filter: (info) => info.vid == 0x1209 && info.usagePage == 0xFF00,
        ).first;

  final hid = await ALLBlueHidDevice.open(target);

  // 2. Track A push stream receives every discrete HidInputReport independently
  final sub = hid.watchInputReports().listen((HidInputReport report) {
    print('Watched Input Report #0x${report.reportId.toRadixString(16)}: '
        '${report.data.length} B');
  });

  try {
    // 3. Exchange Feature Reports (payload never includes a leading reportId byte)
    await hid.sendFeatureReport(0x02, Uint8List.fromList([0x01, 0x64, 0x00]));
    final featurePayload = await hid.getFeatureReport(0x02, maxLength: 64);
    print('Feature #0x02 payload: $featurePayload');

    // 4. Clear stale Track B reports, write Output Report, pull next Input Report
    await hid.clearReadBuffer();
    await hid.writeOutputReport(0x01, Uint8List.fromList([0xA0, 0x01, 0x02, 0x03]));

    final (reportId, data) = await hid.readInputReport(
      maxBytes: 64,
      timeout: const Duration(seconds: 3),
    );
    print('Read Input Report #$reportId: $data');
  } finally {
    await sub.cancel();
    await hid.close();
  }
}
```

### Hardware-Free CI Testing (`CustomHidLoopbackDevice`)

On native `dart:ffi` targets, `CustomHidLoopbackDevice` opens a real `allblue_hid_device_t` via `allblue_hid_open_custom` so tests can verify `Output`, `Input`, and `Feature` report workflows without physical HID hardware:

```dart
import 'dart:typed_data';
import 'package:allblue_hid/allblue_hid.dart';

Future<void> testHidLoopback() async {
  final dev = await CustomHidLoopbackDevice.open(echoOutputToInput: true);
  await dev.sendFeatureReport(0x01, Uint8List.fromList([0x10, 0x20]));
  assert((await dev.getFeatureReport(0x01)).length == 2);

  await dev.writeOutputReport(0x03, Uint8List.fromList([0xAA, 0xBB]));
  final (id, payload) = await dev.readInputReport(maxBytes: 16);
  assert(id == 0x03 && payload.length == 2);
  await dev.close();
}
```

---

## Public API Reference

### `ALLBlueHidDevice` Contract

| Member | Signature | Description |
| :--- | :--- | :--- |
| `devices` | `static Future<List<ALLBlueHidInfo>> devices({HidDeviceFilter? filter})` | Immediate snapshot of attached HID devices matching `filter`. |
| `discover` | `static Stream<ALLBlueHidInfo> discover({HidDeviceFilter? filter, int queueCapacity = 256})` | Live HID arrival stream; canceling stops native hotplug monitors. |
| `open` | `static Future<ALLBlueHidDevice> open(ALLBlueHidInfo info)` | Opens a discovered `ALLBlueHidInfo` descriptor. |
| `openPath` | `static Future<ALLBlueHidDevice> openPath(String deviceIdOrPath)` | Opens directly by OS device path or WebHID synthetic ID. |
| `registerRuntime` | `static void registerRuntime(ALLBlueHidRuntime? runtime)` | Injects a custom or mock `ALLBlueHidRuntime`. |
| `writeOutputReport` | `Future<int> writeOutputReport(int reportId, Uint8List payload)` | Sends an Output report (`0` = unnumbered, `1..255` = numbered); returns bytes written. |
| `readInputReport` | `Future<(int reportId, Uint8List data)> readInputReport({int maxBytes = 64, Duration timeout = const Duration(seconds: 5)})` | **Track B**: Pops the next discrete Input report before `timeout`. |
| `sendFeatureReport` | `Future<void> sendFeatureReport(int reportId, Uint8List payload)` | Sends a Feature report (`0..255`) with pure `payload` bytes. |
| `getFeatureReport` | `Future<Uint8List> getFeatureReport(int reportId, {int maxLength = 64})` | Reads a Feature report payload stripped of any leading report-ID byte. |
| `watchInputReports` | `Stream<HidInputReport> watchInputReports({int queueCapacity = 256})` | **Track A**: Independent Broadcast-Tee stream of `HidInputReport(reportId, data)`. |
| `clearReadBuffer` | `Future<void> clearReadBuffer()` | **Track B**: Clears queued `readInputReport` items without disturbing `watchInputReports()`. |
| `close` | `Future<void> close()` | Idempotently closes the HID handle and releases native/browser resources. |

### `ALLBlueHidInfo`, `HidBusType` & Exceptions

- **`ALLBlueHidInfo`**: `id`, `path`, `vid`, `pid`, `releaseNumber`, `usagePage`, `usage`, `busType` (`HidBusType`), `serialNumber`, `manufacturer`, `product`, `maxInputReportLen`, `maxOutputReportLen`, `maxFeatureReportLen`.
- **`HidBusType`**: `unknown (0)`, `usb (1)`, `bluetooth (2)`, `bleHogp (3)`.
- **Sealed `ALLBlueHidException`** (`HidErrorCode`): `ALLBlueHidInvalidArgException (-1)`, `ALLBlueHidNotFoundException (-2)`, `ALLBlueHidPermissionException (-3)`, `ALLBlueHidTimeoutException (-4)`, `ALLBlueHidDisconnectedException (-5)`, `ALLBlueHidPacketTooBigException (-6)`, `ALLBlueHidUnsupportedException (-7)`, `ALLBlueHidBusyException (-8)`, `ALLBlueHidIoException (-9)`, `ALLBlueHidInternalException (-10)`.

---

## Platform Setup, Permissions & Native Assets

| Platform | Backend | Setup & Permission Notes |
| :--- | :--- | :--- |
| **Windows** | Win32 `HidD` + Bluetooth HID | Enumerates with `dwDesiredAccess = 0` so system-exclusive keyboards/mice still expose `usagePage`/`usage` cleanly; vendor HID collections (`0xFF00..0xFFFF`) open driverlessly out of the box. |
| **macOS** | `IOHIDManager` (`CFRunLoop`) | Covers USB HID, Bluetooth Classic HID, and BLE HOGP HID. Vendor-defined usage pages (`0xFF00..0xFFFF`) require zero TCC Input Monitoring prompts. |
| **Linux** | `/sys/class/hidraw` + `/dev/hidraw*` | Grant non-root access via `/etc/udev/rules.d/99-allblue-hid.rules`:<br>`KERNEL=="hidraw*", ATTRS{idVendor}=="1209", MODE="0660", GROUP="plugdev"` |
| **Android** | USB HID (`usbfs` `0x03`) + `HidHost` | Request USB OTG permission for direct USB HID peripherals; Bluetooth HID devices pair via system Settings. |
| **iOS** | — | Not supported — iOS does not expose generic HID report devices to third-party apps (use [`allblue_ble`](https://pub.dev/packages/allblue_ble) GATT or [`allblue_classic`](https://pub.dev/packages/allblue_classic) MFi). |
| **Flutter Web** | `navigator.hid` (`WebALLBlueHidRuntime`) | Works out of the box over `https://` or `http://localhost` in Chromium browsers. Call `navigator.hid.requestDevice({ filters: [...] })` from a user gesture once so granted devices appear in `ALLBlueHidDevice.devices()` (note browser blocklist on top-level keyboard/FIDO collections). |

### Native Binary Resolution (`allblue_hid/hook/build.dart`)

Resolves `liballblue_hid` (`allblue_hid_bindings`) in 4 steps via environment variables or `--define=KEY=VALUE`: `ALLBLUE_LIB_DIR` -> `ALLBLUE_BUILD_FROM_SOURCE=1` (`cargo build -p allblue-hid-ffi --profile release-ffi`) -> `ALLBLUE_CACHE_DIR` -> SHA-256 verified `ALLBLUE_MIRROR_URL` download (honoring `ALLBLUE_OFFLINE=1`).

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Output write progress

Use `device.writeReport(reportId, payload, onSubmitted: callback)` to track one
output report and `await device.cancelWrites()` to cancel admitted outputs.
The report ID and any OS padding are excluded from all byte counts. The
operation preserves a discrete report and returns its terminal outcome,
confirmation level and confirmed, unknown and unsent payload counts. A null
unknown count means the host cannot observe whether the attempted report was
submitted. Only a host that observes submission emits the callback. A new
output after cancellation gets a new ticket. Input and feature reports have
independent lifetimes.

```dart
final pending = device.writeReport(2, payload, onSubmitted: showSubmitted);
// The Cancel handler can call await device.cancelWrites().
final result = await pending;
showProgress(result.outcome, result.confirmedBytes, result.unsubmittedBytes);
```


### Native HID open retry

Pass a `HidOpenRetry` to `ALLBlueHidDevice.open(info, retry: retry)` to
limit all acquisition attempts under one deadline. Use a `HidOpenCancelToken`
to stop a pending open. On Android, `openAndroidFd` uses the caller's granted
USB descriptor and keeps an independent native handle for the result.
