![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_classic

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.2.0-0a7ea4.svg)](https://pub.dev/packages/allblue_classic)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

> **ALLBlue Marine Codename — Sharktooth (Bluetooth Classic SPP & Apple MFi)**: Sustained high-throughput Bluetooth Classic RFCOMM Serial Port Profile (`SPP 0x1101`) sockets and iOS/macOS Apple MFi `ExternalAccessory` (`EASession`) byte streams.

`allblue_classic` is the modular Bluetooth Classic transport package for ALLBlue across Android, iOS (MFi), macOS, Windows, and Linux. Install `allblue_classic` directly when targeting paired Classic receipt/label printers, barcode scanners, OBD-II adapters, or MFi-certified iOS hardware without adding BLE GATT or USB Host dependencies. *(For multi-transport apps, install [`allblue`](https://pub.dev/packages/allblue) instead.)*

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ | — |
| **Bluetooth Classic** *(Apple MFi ExternalAccessory)* | — | ✅ | ✅ | — | — | — |

---

## Installation

```sh
flutter pub add allblue_classic
# Pure Dart CLI / desktop:
dart pub add allblue_classic
```

`allblue_classic` depends on [`allblue_core`](https://pub.dev/packages/allblue_core) and re-exports `ClassicEndpoint`, `ClassicDetail`, `ALLBlueChannel`, `ALLBlueDevice`, `WriteMode`, and `ALLBlueException` from `package:allblue_classic/allblue_classic.dart`.

---

## Architecture & OS Transport Routing

```text
  ALLBlueClassic.open(ClassicEndpoint)
         |
         +--> Windows : Winsock2 WSASocketW(AF_BTH, BTHPROTO_RFCOMM) + SDP port=0 + WSAEventSelect
         +--> Linux   : BlueZ ProfileManager1 FD handoff / BTPROTO_RFCOMM + non-blocking poll()
         +--> Android : cancelDiscovery() + secure/insecure BluetoothSocket + timeout watchdog
         +--> macOS   : IOBluetoothRFCOMMChannel (SPP) OR EASession when mfiProtocol is set
         +--> iOS     : EAAccessoryManager + EASession on dedicated io.allblue.mfi NSRunLoop thread
         +--> Web     : ClassicWebDriver -> throws explicit UnsupportedError (no browser RFCOMM API)
                                 |
                                 v
                  Unified ALLBlueChannel
          Track A: watch() / watchState()  |  Track B: read() / readExact() / tryRead()
```

---

## Quick Start

### Selecting an RFCOMM server channel

On Linux, Windows, and macOS, pass a known server channel from 1 through 30 to bypass service discovery:

```dart
final ch = await ALLBlue.open(ClassicEndpoint(deviceId: peerId, rfcommChannel: 17));
try {
  await ch.write(payload);
} finally {
  await ch.close();
}
```

Omit `rfcommChannel` to discover the channel by service UUID. A custom UUID or an MFi protocol string conflicts with an explicit channel. Android's public RFCOMM socket API selects a UUID. On iOS, ExternalAccessory opens a protocol declared by the application. An explicit channel on either platform returns unsupported. Web and MiniApp have no Classic backend.

### 1. Enumerate Paired Classic / MFi Devices & Open an RFCOMM Channel

```dart
import 'dart:io' show Platform;
import 'dart:typed_data';
import 'package:allblue_classic/allblue_classic.dart';

Future<void> sendOverClassic(Uint8List payload) async {
  // 1. Snapshot paired RFCOMM peripherals or attached Apple MFi accessories
  final paired = await ALLBlueClassic.devices(
    filter: (d) => d.detail is ClassicDetail && (d.detail as ClassicDetail).paired,
  );
  for (final dev in paired) {
    print('Paired Classic device: ${dev.id} (${dev.name})');
  }

  // 2. Construct a cross-platform ClassicEndpoint (or use paired.first.toEndpoint())
  final endpoint = Platform.isIOS
      ? const ClassicEndpoint(
          deviceId: '00112233-4455-6677-8899-AABBCCDDEEFF', // Accessory serial/name or '*'
          mfiProtocol: 'com.vendor.datapath',
          connectTimeout: Duration(seconds: 8),
        )
      : const ClassicEndpoint(
          deviceId: 'AA:BB:CC:11:22:33',
          sppUuid: kClassicSppUuid,
          secure: true,
          connectTimeout: Duration(seconds: 8),
        );

  final ch = await ALLBlueClassic.open(endpoint);

  // 3. Concurrent Track A wire-tap + Track B command-response readExact()
  final tap = ch.watch().listen((chunk) {
    print('Classic RX wire-tap: ${chunk.length} B');
  });

  try {
    await ch.clearReadBuffer();
    await ch.write(payload);
    final reply = await ch.readExact(4, timeout: const Duration(seconds: 3));
    print('Classic reply: $reply');
  } finally {
    await tap.cancel();
    await ch.close();
  }
}
```

### 2. Custom SPP UUID with Unauthenticated (`secure: false`) RFCOMM

```dart
import 'package:allblue_classic/allblue_classic.dart';

Future<void> openCustomSpp() async {
  final ch = await ALLBlueClassic.open(const ClassicEndpoint(
    deviceId: '00:11:22:33:AA:BB',
    sppUuid: '94f39d29-7d6d-437d-973b-fba39e49d4ee',
    secure: false, // Uses createInsecureRfcommSocketToServiceRecord on Android
    connectTimeout: Duration(seconds: 5),
    ringCapacity: 131072,
  ));
  await ch.close();
}
```

---

## Public API Reference

### `ALLBlueClassic`, Constants & Web Guard

| Symbol | Signature / Value | Description |
| :--- | :--- | :--- |
| `kClassicSppUuid` | `'00001101-0000-1000-8000-00805f9b34fb'` | Standard Bluetooth Serial Port Profile (`0x1101`) 128-bit UUID. |
| `ALLBlueClassic.open` | `Future<ALLBlueChannel> open(ClassicEndpoint endpoint)` | Opens an RFCOMM SPP socket or Apple MFi `EASession`. |
| `ALLBlueClassic.devices` | `Future<List<ALLBlueDevice>> devices({DeviceFilter? filter})` | Returns paired Bluetooth Classic devices and connected MFi accessories. |
| `ALLBlueClassic.discover` | `Stream<ALLBlueDevice> discover({DeviceFilter? filter, int queueCapacity = 256})` | Streams live Classic inquiry results and accessory arrivals until canceled. |
| `ClassicWebDriver` | `const ClassicWebDriver()` | Explicit `ALLBlueRuntime` guard throwing `UnsupportedError` on Flutter Web. |

### `ClassicEndpoint` & `ClassicDetail`

| Field | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `ClassicEndpoint.deviceId` | `String` | *(required)* | Bluetooth `BD_ADDR` (`AA:BB:CC:DD:EE:FF`) or MFi accessory identifier (`*` matches first protocol hit). |
| `ClassicEndpoint.sppUuid` | `String?` | `null` | RFCOMM service UUID (`null` defaults to standard SPP `0x1101` in native backend). |
| `ClassicEndpoint.mfiProtocol` | `String?` | `null` | Reverse-DNS Apple `ExternalAccessory` protocol string (required on iOS). |
| `ClassicEndpoint.secure` | `bool` | `true` | Authenticated/encrypted RFCOMM link (`true`) vs insecure RFCOMM (`false`). |
| `ClassicEndpoint.connectTimeout` | `Duration` | `10s` | Socket / session establishment timeout enforced across all OS backends. |
| `ClassicEndpoint.ringCapacity` | `int` | `0` | Track B ring-buffer capacity (`0` uses core default capacity). |
| `ClassicDetail` | `DeviceDetail` | — | Discovery metadata: `bool paired`, `int? rssi`, `List<String> sppUuids`, `List<String> mfiProtocols`. |

---

## Platform Setup & Permissions

### Android (`BluetoothSocket`)

`allblue_classic` bundles an `AndroidManifest.xml` declaring `BLUETOOTH_CONNECT` and `BLUETOOTH_SCAN` (plus legacy `BLUETOOTH` and `BLUETOOTH_ADMIN` for `maxSdkVersion="30"`).

- **Android 12+ (API 31+)**: Request `android.permission.BLUETOOTH_CONNECT` (and `BLUETOOTH_SCAN` if calling `ALLBlueClassic.discover()`) at runtime before opening a channel.
- **Discovery Contention**: Native `ALLBlueClassicBridge` automatically calls `BluetoothAdapter.cancelDiscovery()` before `socket.connect()` so active inquiry scans never starve baseband connection setup.
- **Android host**: Add `allblue_flutter` to register the application context and foreground activity automatically.

### iOS & macOS (Apple MFi `ExternalAccessory` & macOS SPP)

iOS restricts Bluetooth Classic byte streams to Apple MFi-certified hardware via `ExternalAccessory.framework` (non-MFi standard SPP is only permitted by Apple on macOS via `IOBluetooth`):

1. Add `NSBluetoothAlwaysUsageDescription` to `Info.plist`.
2. Declare every MFi protocol string your hardware exposes under `UISupportedExternalAccessoryProtocols` in `ios/Runner/Info.plist` (and `macos/Runner/Info.plist` when using MFi on macOS):

```xml
<key>NSBluetoothAlwaysUsageDescription</key>
<string>Connects to Bluetooth accessories for data transfer.</string>
<key>UISupportedExternalAccessoryProtocols</key>
<array>
    <string>com.vendor.datapath</string>
</array>
```

3. On macOS App Sandbox, enable `<key>com.apple.security.device.bluetooth</key><true/>` in your `.entitlements` files. Bundled `PrivacyInfo.xcprivacy` is included automatically.

### Windows, Linux & Web

- **Windows**: Pair the device once in Windows Bluetooth Settings; Winsock2 `AF_BTH` resolves the remote RFCOMM channel dynamically via SDP (`port = 0`).
- **Linux**: Ensure BlueZ `bluetoothd` is running and the peripheral is paired/trusted (`bluetoothctl pair <MAC>`).
- **Flutter Web**: Web browsers do not expose Bluetooth Classic RFCOMM or MFi APIs; `ClassicWebDriver` fails fast with `UnsupportedError`. Use [`allblue_ble`](https://pub.dev/packages/allblue_ble), [`allblue_usb`](https://pub.dev/packages/allblue_usb), or [`allblue_serial`](https://pub.dev/packages/allblue_serial) for browser targets.
- **Native Assets**: `liballblue` resolution is handled by `allblue_core/hook/build.dart` (`ALLBLUE_LIB_DIR`, `ALLBLUE_BUILD_FROM_SOURCE=1`, `ALLBLUE_CACHE_DIR`, `ALLBLUE_MIRROR_URL`, `ALLBLUE_OFFLINE=1`).

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### MFi commissioning

Declare the protocol in `UISupportedExternalAccessoryProtocols`. Subscribe before
opening the iOS picker. Native macOS also supports accessory observations.

```dart
final updates = ALLBlueClassic.watchAccessories().listen((event) {
  updateAccessory(event.device.id, event.attached);
});
try {
  await ALLBlueClassic.showAccessoryPicker();
  final devices = await ALLBlueClassic.devices();
  final peer = devices.singleWhere((device) => device.id == selectedId);
  final channel = await ALLBlueClassic.open(
    ClassicEndpoint(deviceId: peer.id, mfiProtocol: declaredMfiProtocol),
  );
  try {
    await channel.write(payload);
  } finally {
    await channel.close();
  }
} finally {
  await updates.cancel();
}
```
