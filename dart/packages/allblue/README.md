![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.2.0-0a7ea4.svg)](https://pub.dev/packages/allblue)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

`allblue` is the full-stack umbrella package for the ALLBlue Dart and Flutter ecosystem. It re-exports [`allblue_core`](https://pub.dev/packages/allblue_core) alongside all five transport plugins, bundles the lightweight `allblue_wasm.wasm` WebAssembly state machine asset, and automatically installs `CompositeWebRuntime` on Flutter Web.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ | — |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | ✅ | — | — | — |
| **USB** *(Bulk / Vendor / Printer / WebUSB)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial / Web Serial)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ | — |
| **HID** *(Standalone `allblue-hid` / WebHID)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion.

---

## Choosing the Right Package

ALLBlue splits its `pub.dev` footprint into modular packages so single-transport mobile apps never inherit unused manifest permissions:

| Package | Marine Codename | When to Install Directly |
| :--- | :--- | :--- |
| **`allblue`** *(this package)* | **The Legendary Sea** | Multi-transport apps, cross-bus `Transport.all` discovery, and zero-config Flutter Web (`allblue_wasm.wasm` bundled). |
| [`allblue_core`](https://pub.dev/packages/allblue_core) | **Ocean Core** | Pure-Dart protocol framing libraries or lean single-transport apps paired with one `allblue_*` transport plugin. |
| [`allblue_ble`](https://pub.dev/packages/allblue_ble) | **Flying Fish** | BLE GATT Central + Web Bluetooth apps without Classic RFCOMM or USB Host permissions. |
| [`allblue_classic`](https://pub.dev/packages/allblue_classic) | **Sharktooth** | Bluetooth Classic RFCOMM SPP and Apple MFi `ExternalAccessory` apps on native platforms. |
| [`allblue_usb`](https://pub.dev/packages/allblue_usb) | **Remora** | Driverless Windows `UsbPrint`/`WinUSB`, macOS/Linux USB, Android OTG, and WebUSB apps without Bluetooth permissions. |
| [`allblue_serial`](https://pub.dev/packages/allblue_serial) | **Electric Eel** | Desktop TTY/COM, rootless Android USB-UART, and Web Serial apps without Bluetooth permissions. |
| [`allblue_net`](https://pub.dev/packages/allblue_net) | **Dolphin** | Raw TCP/UDP, parameterized UDP/mDNS discovery and device hotspot association. |
| [`allblue_flutter`](https://pub.dev/packages/allblue_flutter) | Android host plugin | Add to Flutter Android apps to supply application context and foreground activity. |
| [`allblue_hid`](https://pub.dev/packages/allblue_hid) | **Anglerfish** | **Standalone** discrete HID `Output` / `Input` / `Feature` report SDK (zero dependency on `allblue_core`). |

---

## Installation

```sh
# Flutter app (Android, iOS, macOS, Windows, Linux, Web):
flutter pub add allblue

# Pure Dart CLI, desktop daemon, or test suite:
dart pub add allblue
```

---

## Device access

Use `ALLBlue.accessStatus(request)` to check prerequisites without a prompt.
Call `ALLBlue.requestAccess(request)` from the user's action to authorize a
discovery or open, select a device, or pair a Classic device on supported
hosts. Use the returned endpoint to retain the selected device identity.

```dart
final request = AccessRequest.open(device.toEndpoint());
final result = await ALLBlue.requestAccess(request);
if (result.status == AccessStatus.ready && result.endpoint != null) {
  final channel = await ALLBlue.open(result.endpoint!, interactive: false);
  await channel.close();
}
```

Android USB clients using Flutter need `allblue_flutter` to supply the Android
host context and foreground activity. The shared Android host checks the
current attachment again at open. An operation-bound consent result
(`requiresOperation`) can proceed through `ALLBlue.open(..., interactive: true)`.

## Architecture & Broadcast-Tee Data Flow

Every transport resolves its physical parameters once at `ALLBlue.open(endpoint)` and returns the same `ALLBlueChannel`. Inbound bytes split across an isolated **Broadcast-Tee** so background `watch()` wire-taps and foreground `readExact()` command-response exchanges never steal bytes from each other:

```text
                    package:allblue/allblue.dart
                                 |
          +----------------------+----------------------+
          | Native (dart:ffi)                           | Browser (dart:js_interop)
          v                                             v
  Worker Isolate + Doorbell Queues             ALLBlueWeb -> CompositeWebRuntime
  hook/build.dart -> liballblue                packages/allblue/wasm/allblue_wasm.wasm
  (BLE | Classic | USB | Serial | Net)         (Web Bluetooth | WebUSB | Web Serial)
          |                                             |
          +----------------------+----------------------+
                                 v
                  Unified ALLBlueChannel
                                 |
  Inbound RX ---> [ Broadcast-Tee ] ---> Track A: watch() for bytes / watchPackets() for packets
                         |               (independent push streams; zero byte-stealing)
                         |
                         +-------------> Track B: read() / readExact() / tryRead()
                                         (bounded DropOldest ring; clearReadBuffer() isolated)

  Outbound TX <-- [   WriteMode   ] <--- defaultMode (0) | singlePacket (1) | chunked (2)
                                         ivtFf03 (3) | customFlow (1000)
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. If an older native library lacks the query, the SDK returns an empty set. Browser builds inspect the available browser APIs and configured host adapters. Custom runtimes can implement `TransportCapabilitiesRuntime`.

```dart
final available = ALLBlue.supportedTransports;
final showUsb = ALLBlue.supportsTransport(Transport.usb);
final access = await ALLBlue.accessStatus(
  const AccessRequest.discover(Transport.usb),
);
if (access.status == AccessStatus.unsupported) print(access.message);
```

## Quick Start

```dart
import 'dart:typed_data';
import 'package:allblue/allblue.dart';

Future<void> main() async {
  // 1. Snapshot attached or paired devices across every supported transport
  final attached = await ALLBlue.devices(
    transport: Transport.all,
    filter: (d) => switch (d.detail) {
      UsbDetail(:final vid) => vid == 0x0FE6,
      BleDetail(:final connectable) => connectable,
      _ => false,
    },
  );

  // 2. Or stream live discovery / hotplug events; canceling stops OS radio scans
  final device = attached.isNotEmpty
      ? attached.first
      : await ALLBlue.discover(
          transport: Transport.ble,
          filter: (d) =>
              d.detail is BleDetail &&
              (d.detail as BleDetail).rssi > -75 &&
              (d.name?.startsWith('PRN-') ?? false),
        ).first;

  // 3. Convert any ALLBlueDevice directly to its typed endpoint (or construct one)
  final ch = await ALLBlue.open(device.toEndpoint());

  // 4. Track A push wire-tap runs concurrently without consuming Track B bytes
  final tap = ch.watch().listen((chunk) {
    print('Wire-tap RX: ${chunk.length} bytes');
  });

  try {
    await ch.clearReadBuffer();
    await ch.write(Uint8List.fromList([0x10, 0x04, 0x01]));
    final status = await ch.readExact(1, timeout: const Duration(seconds: 2));
    print('Device status byte: 0x${status.first.toRadixString(16)}');
  } finally {
    await tap.cancel();
    await ch.close();
  }
}
```

### Opening Specific Transports Directly

```dart
import 'dart:typed_data';
import 'package:allblue/allblue.dart';

Future<void> openByTransport(Uint8List payload) async {
  // BLE with built-in IVT FF03 credit + dynamic MTU negotiation
  final ble = await ALLBlue.open(const BleEndpoint(
    deviceId: 'AA:BB:CC:11:22:33',
    profile: BleProfile.ivtFf00,
    writeMode: WriteMode.ivtFf03,
  ));
  await ble.write(payload);
  await ble.close();

  // Bluetooth Classic SPP RFCOMM (or Apple MFi via mfiProtocol)
  final classic = await ALLBlue.open(const ClassicEndpoint(
    deviceId: 'AA:BB:CC:44:55:66',
    sppUuid: kClassicSppUuid,
    secure: true,
  ));
  await classic.write(payload);
  await classic.close();

  // Driverless USB (auto-probes UsbPrint -> WinUSB -> libusb on Windows)
  final usb = await ALLBlue.open(const UsbEndpoint(
    vid: 0x0FE6,
    pid: 0x811E,
    backend: UsbBackend.auto,
  ));
  await usb.write(payload);
  await usb.close();

  // 8-bit clean Serial / UART with RTS/CTS hardware flow control
  final serial = await ALLBlue.open(const SerialEndpoint(
    path: '/dev/ttyUSB0',
    baudRate: 115200,
    flowControl: SerialFlowControl.rtsCts,
  ));
  await serial.write(payload);
  await serial.close();
}
```

---

## Public API Summary

### Global `ALLBlue` Entrypoint

| Member | Signature | Description |
| :--- | :--- | :--- |
| `open` | `Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint)` | Connects to a `BleEndpoint`, `ClassicEndpoint`, `UsbEndpoint`, or `SerialEndpoint`. |
| `devices` | `Future<List<ALLBlueDevice>> devices({Transport transport = Transport.all, DeviceFilter? filter})` | Returns an immediate snapshot of connected, paired, or attached devices matching `filter`. |
| `discover` | `Stream<ALLBlueDevice> discover({Transport transport = Transport.all, DeviceFilter? filter, int queueCapacity = 256})` | Streams live BLE/Classic scans and USB/Serial hotplug arrivals; canceling stops OS scans immediately. |
| `isDiscovering` | `Future<bool> isDiscovering(Transport transport)` | Reads the current discovery activity. |
| `watchDiscoveryState` | `Stream<bool> watchDiscoveryState({Transport transport = Transport.all})` | Emits the initial state and each transition. |
| `registerRuntime` | `void registerRuntime(ALLBlueRuntime? runtime)` | Overrides the active `ALLBlueRuntime` (used for custom Web adapters or deterministic tests). |

```dart
final state = ALLBlue.watchDiscoveryState(transport: Transport.net)
    .listen((active) => print('Searching: $active'));
try {
  print(await ALLBlue.isDiscovering(Transport.net));
} finally {
  await state.cancel();
}
```


On Web, USB and serial discovery share one browser connection listener per
transport. Web Bluetooth becomes active when a granted device acknowledges its
advertisement watch. Reading the granted-device list alone leaves discovery idle. An explicit selector with no browser backend reports
`ALLBlueUnsupportedException`. The aggregate selector observes installed backends.

Dart and Flutter callers can bound an open across access preparation, connection attempts, and retry waits on native platforms and the Web.

```dart
final cancel = OpenCancelToken();
final channel = await ALLBlue.open(endpoint, retry: const OpenRetry(
  maxAttempts: 2,
  delay: Duration(milliseconds: 300),
  timeout: Duration(seconds: 8),
), cancelToken: cancel);
try {
  // Use the opened channel.
} finally {
  await channel.close();
}
```

Call `cancel.cancel()` while the open is pending to stop waiting. Browser
adapters retry busy or timed-out physical acquisition of the selected device.
Native callers use the shared transport retry policy, including retries for a refused TCP connection. The default is one attempt.

### Unified `ALLBlueChannel` (11 Members)

| Member | Signature | Track / Role |
| :--- | :--- | :--- |
| `state` | `ConnectionState get state` | `connecting (0)`, `connected (1)`, `disconnecting (2)`, `disconnected (3)`. |
| `maxPacketSize` | `int get maxPacketSize` | Negotiated single-packet outbound payload limit in bytes. |
| `write` | `Future<void> write(Uint8List data, {WriteMode mode = WriteMode.defaultMode})` | Sends `data` under `defaultMode`, `singlePacket`, `chunked`, `ivtFf03`, or `customFlow`. |
| `read` | `Future<Uint8List> read({int maxBytes = 4096, Duration timeout = const Duration(seconds: 2)})` | **Track B**: Pulls up to `maxBytes` before `timeout`. |
| `readExact` | `Future<Uint8List> readExact(int length, {Duration timeout = const Duration(seconds: 2)})` | **Track B**: Accumulates and returns exactly `length` bytes before `timeout`. |
| `tryRead` | `Future<Uint8List> tryRead({int maxBytes = 4096})` | **Track B**: Non-blocking drain of currently buffered bytes. |
| `clearReadBuffer` | `Future<void> clearReadBuffer()` | **Track B**: Clears stale command-response bytes without disturbing `watch()` subscribers. |
| `watch` | `Stream<Uint8List> watch({int queueCapacity = 65536})` | **Track A**: Independent Broadcast-Tee push stream; never steals bytes from Track B. |
| `watchState` | `Stream<ConnectionState> watchState()` | **Track A**: Emits `ConnectionState` transitions (including asynchronous peer disconnects). |
| `setCustomFlow` | `Future<void> setCustomFlow(CustomFlowConfig? config)` | Installs or clears (`null`) a synchronous `CustomFlowConfig` credit/MTU parser. |
| `close` | `Future<void> close()` | Idempotently closes the transport and frees native/WASM handles. |

---

## Flutter Web Configuration (`ALLBlueWeb`)

On Flutter Web, `allblue` automatically fetches `assets/packages/allblue/wasm/allblue_wasm.wasm` (with fallback to `packages/allblue/wasm/allblue_wasm.wasm` for standalone Dart web builds) on first `ALLBlue` call. To supply preloaded WASM bytes, a custom CDN URL, or mock Web host adapters, call `ALLBlueWeb.configure` before opening channels:

```dart
import 'package:allblue/allblue.dart';

ALLBlueWeb.configure(
  wasmSource: 'assets/packages/allblue/wasm/allblue_wasm.wasm',
  // Optional: wasmModule: preloadedBytes, bleHost: ..., usbHost: ..., serialHost: ...
);
```

Browser hardware APIs (`navigator.bluetooth`, `navigator.usb`, `navigator.serial`) require a secure context (`https://` or `http://localhost`), a Chromium-based browser, and a user gesture when invoking initial browser device permission choosers.

---

## Supported Transports & Platforms

| Transport | Windows | macOS | Linux | iOS | Android | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ D-Bus | CoreBluetooth | `BluetoothGatt` | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | `IOBluetooth` / EA | BlueZ RFCOMM | `ExternalAccessory` | `BluetoothSocket` | — |
| **USB** *(Bulk / Vendor / Printer)* | `UsbPrint` + `WinUSB` + `libusb` | `IOKit` + `libusb` | `usbfs` + `libusb` | — | USB Host (OTG FD) | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 Overlapped COM | POSIX `termios` | POSIX `termios` | — | USB-Serial OTG | Web Serial |
| **Net** *(TCP / UDP)* | Winsock | BSD sockets | Linux sockets | BSD sockets | Android sockets | — |
| **HID** *(Standalone [`allblue_hid`](https://pub.dev/packages/allblue_hid))* | Win32 `HidD` + BT | `IOHIDManager` | `hidraw` / `uhid` | — | `HidHost` + USB | WebHID |

### Platform Permissions Checklist

- **Android**: `allblue` merges manifest declarations from `allblue_ble`, `allblue_classic`, `allblue_usb`, and `allblue_serial`. Request `BLUETOOTH_SCAN` and `BLUETOOTH_CONNECT` at runtime on Android 12+ (or `ACCESS_FINE_LOCATION` on Android <= 11 for BLE scans), and grant USB OTG permission via `ALLBlueUsbPlugin.requestPermission` when opening USB / USB-Serial devices.
- **iOS & macOS**: Add `NSBluetoothAlwaysUsageDescription` to `Info.plist` for Bluetooth; add `UISupportedExternalAccessoryProtocols` for MFi Classic accessories; enable `com.apple.security.device.bluetooth`, `com.apple.security.device.usb`, or `com.apple.security.device.serial` in macOS App Sandbox entitlements as needed.
- **Linux**: Ensure `bluetoothd` is active for BLE/Classic, add your user to `dialout`/`uucp` for `/dev/ttyUSB*`, and configure `udev` rules for unprivileged `usbfs` access.
- **Native Assets Overrides**: `allblue_core`'s `hook/build.dart` honors `ALLBLUE_LIB_DIR`, `ALLBLUE_BUILD_FROM_SOURCE=1`, `ALLBLUE_CACHE_DIR`, `ALLBLUE_MIRROR_URL`, and `ALLBLUE_OFFLINE=1` (via environment variables or `--define=KEY=VALUE`).

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Browser device access

Call the chooser directly from the Add Device button. Selection starts before
the runtime loads WASM. The returned endpoint retains the chosen browser object
and the template's channel options.

```dart
Future<void> onAddPrinterPressed() async {
  final grant = await ALLBlue.requestAccess(AccessRequest.select(
    const UsbEndpoint(vid: 0x0fe6, pid: 0x811e),
  ));
  if (grant.status != AccessStatus.ready) return;
  final target = grant.endpoint!;
  final channel = await ALLBlue.open(target, interactive: false);
  try {
    await channel.write(printBytes);
  } finally {
    await channel.close();
  }
}
```

Use `AccessRequest.select(const BleEndpoint(deviceId: ''))` for Web Bluetooth
and `AccessRequest.select(const SerialEndpoint(path: '', baudRate: 115200))`
for Web Serial. Before reconnecting, `ALLBlue.accessStatus(AccessRequest.open(target))`
silently checks the current grant. A missing exact target returns
`AccessStatus.unavailable`. Browsers require a secure context and a user
gesture for first-time selection. Browser APIs do not expose Classic pairing.

For a Classic host that supports app-handled challenges, use
`AccessRequest.pair(endpoint, handler: handlePrompt)`. The callback can await
your UI and return a `PairingReply` for the one prompt it receives. Use a
pairing request without a handler on hosts with system-owned pairing UI.
