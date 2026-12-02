![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_usb

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.1.0-0a7ea4.svg)](https://pub.dev/packages/allblue_usb)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

> **ALLBlue Marine Codename — Remora (Driverless Desktop USB, Android OTG & WebUSB)**: Suction-pad plug-and-attach USB Bulk, Vendor-class, and Printer-class I/O across Windows (`UsbPrint` + `WinUSB` + `libusb`), macOS (`IOKit`), Linux (`usbfs`), Android USB Host OTG, and Flutter Web (`navigator.usb`).

`allblue_usb` is the modular direct-USB transport package for ALLBlue. Install `allblue_usb` directly when building USB-connected POS terminals, label/receipt printers, industrial instruments, or WebUSB browser tools so your Android/macOS app never declares unused Bluetooth permissions. *(For multi-transport apps or bundled Web WASM assets, install [`allblue`](https://pub.dev/packages/allblue) instead.)*

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Driverless `UsbPrint` (`usbprint.sys`) | — | — | — | ✅ | — | — |
| USB Bulk / Vendor Transfer | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| Android OTG Permission & FD Handoff | ✅ | — | — | — | — | — |
| WebUSB (`navigator.usb` + WASM) | — | — | — | — | — | ✅ |
| `devices` / `discover` | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| `open` / `close` | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| `watch` + `readExact` (Broadcast-Tee) | ✅ | — | ✅ | ✅ | ✅ | ✅ |

---

## Installation

```sh
flutter pub add allblue_usb
# Pure Dart CLI / desktop service:
dart pub add allblue_usb
```

`allblue_usb` pulls in [`allblue_core`](https://pub.dev/packages/allblue_core) and re-exports `UsbEndpoint`, `UsbBackend`, `UsbDetail`, `ALLBlueChannel`, `ALLBlueDevice`, `WriteMode`, and `ALLBlueException` from `package:allblue_usb/allblue_usb.dart`.

---

## Driverless USB Engine Architecture

```text
  ALLBlueUsb.open(UsbEndpoint(vid, pid, backend: UsbBackend.auto))
         |
         +--> Windows Auto-Probe Decision Tree (zero inbox driver replacement!)
         |       1. UsbBackend.usbPrint : SetupAPI GUID_DEVINTERFACE_USBPRINT + FILE_FLAG_OVERLAPPED
         |                                (preserves Windows Print Spooler & reads IEEE-1284 IDs)
         |       2. UsbBackend.winUsb   : Native WinUSB multi-URB bulk pipeline
         |       3. UsbBackend.libusb   : Dynamic libusb-1.0 (compatible with libusbK & UsbDk)
         |
         +--> Linux   : Native usbfs (auto-detaches conflicting kernel usblp) + libusb
         +--> macOS   : Native IOKit IOUSBHostInterface + libusb
         +--> Android : dup(androidFd) -> direct kernel usbfs async URB submit/reap (zero JNI copy)
         +--> Web     : navigator.usb + UsbWasmChannel (allblue_wasm.wasm Broadcast-Tee engine)
```

---

## Quick Start

### 1. Discover Attached USB Devices & Exchange Bidirectional Commands

```dart
import 'dart:typed_data';
import 'package:allblue_usb/allblue_usb.dart';

Future<void> queryUsbPrinter(Uint8List jobBytes) async {
  // 1. Filter attached USB hardware by Vendor ID
  final devices = await ALLBlueUsb.devices(
    filter: (d) => d.detail is UsbDetail && (d.detail as UsbDetail).vid == 0x0FE6,
  );

  // 2. Open with UsbBackend.auto (or devices.first.toEndpoint())
  final ch = await ALLBlueUsb.open(UsbEndpoint(
    vid: 0x0FE6,
    pid: 0x811E,
    serialNumber: devices.isNotEmpty
        ? (devices.first.detail as UsbDetail).serialNumber
        : null,
    backend: UsbBackend.auto,
    openTimeout: const Duration(seconds: 5),
    ringCapacity: 262144,
  ));

  // 3. Track A background wire-tap never steals bytes from Track B readExact()
  final tap = ch.watch().listen((chunk) {
    print('USB Bulk IN wire-tap: ${chunk.length} B');
  });

  try {
    await ch.clearReadBuffer();
    await ch.write(Uint8List.fromList([0x10, 0x04, 0x01]));
    final status = await ch.readExact(1, timeout: const Duration(seconds: 2));
    print('Printer status: 0x${status.first.toRadixString(16)}');

    await ch.write(jobBytes);
  } finally {
    await tap.cancel();
    await ch.close();
  }
}
```

### 2. Explicit Interface / Endpoint Selection & Android OTG `androidFd`

```dart
import 'package:allblue_usb/allblue_usb.dart';

Future<void> openCompositeOrAndroidUsb({int? detachedAndroidFd}) async {
  final ch = await ALLBlueUsb.open(UsbEndpoint(
    vid: 0x0483,
    pid: 0x5740,
    interfaceNumber: 0,
    inEndpoint: 0x81,
    outEndpoint: 0x01,
    backend: UsbBackend.winUsb,
    androidFd: detachedAndroidFd, // Pass UsbDeviceConnection FD on Android OTG
  ));
  await ch.close();
}
```

---

## Public API Reference

### `ALLBlueUsb` & `UsbBackend`

| Symbol | Signature / Variants | Description |
| :--- | :--- | :--- |
| `ALLBlueUsb.open` | `Future<ALLBlueChannel> open(UsbEndpoint endpoint)` | Opens a bidirectional USB bulk/printer channel. |
| `ALLBlueUsb.devices` | `Future<List<ALLBlueDevice>> devices({DeviceFilter? filter})` | Snapshot of currently attached USB devices (`UsbDetail`). |
| `ALLBlueUsb.discover` | `Stream<ALLBlueDevice> discover({DeviceFilter? filter, int queueCapacity = 256})` | Live USB hotplug arrival stream; canceling stops OS hotplug listeners. |
| `UsbBackend` | `auto (0)`, `usbPrint (1)`, `winUsb (2)`, `libusb (3)` | Selects automatic probing or forces a specific desktop USB driver engine. |

### `UsbEndpoint` Parameters

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `vid` | `int` | *(required)* | 16-bit USB Vendor ID (e.g. `0x0FE6`). |
| `pid` | `int` | *(required)* | 16-bit USB Product ID (e.g. `0x811E`). |
| `serialNumber` | `String?` | `null` | Disambiguates multiple identical `(vid, pid)` devices plugged in simultaneously. |
| `interfaceNumber` | `int?` | `null` | Explicit USB interface number (`null` auto-selects Printer `0x07` -> Vendor `0xFF` -> CDC `0x0A`). |
| `inEndpoint` | `int?` | `null` | Explicit Bulk IN endpoint address such as `0x81` (`null` auto-discovers). |
| `outEndpoint` | `int?` | `null` | Explicit Bulk OUT endpoint address such as `0x01` (`null` auto-discovers). |
| `backend` | `UsbBackend` | `UsbBackend.auto` | Driver backend selector (`auto`, `usbPrint`, `winUsb`, `libusb`). |
| `androidFd` | `int?` | `null` | Authorized Android `UsbDeviceConnection` file descriptor (`dup`-cloned in Rust). |
| `openTimeout` | `Duration` | `5s` | Device claim and open timeout. |
| `ringCapacity` | `int` | `0` | Track B ring-buffer capacity (`0` uses core default capacity). |

---

## Standalone Flutter Web (`navigator.usb` + WASM)

When using `allblue_usb` **standalone** on Flutter Web (without the [`allblue`](https://pub.dev/packages/allblue) umbrella), instantiate `allblue_wasm.wasm` via `loadUsbWasmAbi` and register `UsbWebDriver`:

```dart
import 'dart:typed_data';
import 'package:allblue_core/allblue_core.dart' show ALLBlue;
import 'package:allblue_usb/allblue_usb.dart';

Future<void> initStandaloneUsbWeb(Uint8List wasmBytes) async {
  final wasm = await loadUsbWasmAbi(wasmBytes);
  ALLBlue.registerRuntime(createBrowserUsbWebDriver(wasm));
}
```

- **WebUSB Permission Prerequisite**: Browsers only expose USB devices in `navigator.usb.getDevices()` after the user grants access via `navigator.usb.requestDevice({ filters: [{ vendorId: ... }] })` inside a transient user gesture over `https://` or `http://localhost`. Once authorized, `ALLBlueUsb.devices()`, `ALLBlueUsb.discover()`, and `ALLBlueUsb.open(...)` operate seamlessly.

---

## Platform Setup & Permissions

| Platform | Driver / Permissions Notes |
| :--- | :--- |
| **Windows** | **Zero third-party driver replacement required** for USB Class `0x07` printers (`UsbBackend.usbPrint` opens `usbprint.sys` directly with `FILE_FLAG_OVERLAPPED`) and Microsoft OS 2.0 WCID `WinUSB` peripherals. |
| **Linux** | Grant non-root `usbfs` access via `/etc/udev/rules.d/99-allblue-usb.rules`:<br>`SUBSYSTEM=="usb", ATTR{idVendor}=="0fe6", MODE="0660", GROUP="plugdev"`<br>Run `sudo udevadm control --reload-rules && sudo udevadm trigger`. Conflicting `usblp` kernel bindings are detached automatically. |
| **macOS** | If App Sandbox is enabled, add `<key>com.apple.security.device.usb</key><true/>` to `macos/Runner/*.entitlements`. Bundled `PrivacyInfo.xcprivacy` is included. |
| **Android** | Bundled `AndroidManifest.xml` declares `<uses-feature android:name="android.hardware.usb.host" android:required="false" />`. Initialize host context via `io.allblue.flutter.usb.ALLBlueUsbPlugin.attachContext(context)` and request runtime OTG permission via `ALLBlueUsbPlugin.requestPermission(usbDevice, timeoutMs)` (Android 12–15 `FLAG_MUTABLE` safe) or pass `androidFd` directly. |
| **iOS** | Not supported — iOS does not expose generic USB Host bulk endpoints to apps (use [`allblue_classic`](https://pub.dev/packages/allblue_classic) MFi or [`allblue_ble`](https://pub.dev/packages/allblue_ble)). |
| **Native Assets** | Resolved automatically by `allblue_core/hook/build.dart` (`ALLBLUE_LIB_DIR`, `ALLBLUE_BUILD_FROM_SOURCE=1`, `ALLBLUE_CACHE_DIR`, `ALLBLUE_MIRROR_URL`, `ALLBLUE_OFFLINE=1`). |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
