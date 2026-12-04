![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_ble

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Pub Version](https://img.shields.io/badge/pub-v0.2.0-0a7ea4.svg)](https://pub.dev/packages/allblue_ble)
[![Dart SDK](https://img.shields.io/badge/Dart-%5E3.6.0-0175c2.svg)](https://dart.dev)

> **ALLBlue Marine Codename — Flying Fish (BLE GATT Central & Web Bluetooth)**: Agile low-energy radio bursts, dynamic `ATT_MTU - 3` slicing, OS write-queue backpressure, and `IvtFf03` / `CustomFlow` credit surfing across Android, iOS, macOS, Windows, Linux, and Flutter Web (`navigator.bluetooth`).

`allblue_ble` is the modular Bluetooth Low Energy GATT Central package for ALLBlue. Install `allblue_ble` directly when your Dart or Flutter application communicates exclusively over BLE and you want zero Classic RFCOMM or USB Host permissions merged into your app manifest. *(For multi-transport apps or bundled Web WASM assets, install [`allblue`](https://pub.dev/packages/allblue) instead.)*

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

---

## Installation

```sh
flutter pub add allblue_ble
# Pure Dart CLI / desktop:
dart pub add allblue_ble
```

`allblue_ble` automatically pulls in [`allblue_core`](https://pub.dev/packages/allblue_core) and re-exports all BLE endpoint, detail, flow-control, and `ALLBlueChannel` types from a single `package:allblue_ble/allblue_ble.dart` import.

---

## GATT Profile Resolution & Packet Flow

```text
  ALLBlueBle.open(BleEndpoint)
         |
         +--> 1. GATT Profile Resolver
         |       auto (0)   : probes ivtFf00 -> fscUart -> Nordic NUS -> first write+notify pair
         |       ivtFf00 (1): FF00 service (FF01 notify, FF02 write, optional FF03 flow)
         |       fscUart (2): 49535343-fe7d-... transparent UART characteristics
         |       custom(1000): caller-supplied serviceUuid / writeUuid / notifyUuid / flowUuid
         |
         +--> 2. Ordered CCCD (0x2902) Subscription
         |       flowUuid enabled FIRST -> initial credit/MTU frames captured -> notifyUuid enabled
         |
         +--> 3. Outbound Write Slicer & OS Backpressure
                 singlePacket (1) : 1 write() == 1 GATT PDU (> maxPacketSize -> packetTooBig)
                 chunked (2)      : slices by min(ATT_MTU - 3, overrideChunkSize) + OS queue ready
                 ivtFf03 (3)      : [0x01, credits] & [0x02, mtu_le16] (falls back to chunked if no FF03)
                 customFlow (1000): synchronous CustomFlowConfig.parsePacket -> FlowDecision
```

---

## Quick Start

### 1. Live BLE Scan, `IvtFf03` Credit Surfing & Broadcast-Tee Reads

```dart
import 'dart:typed_data';
import 'package:allblue_ble/allblue_ble.dart';

Future<void> printOverBle(Uint8List rasterPayload) async {
  // Canceling `.first` immediately stops the underlying OS BLE advertisement scan
  final peripheral = await ALLBlueBle.discover(
    filter: (d) =>
        d.detail is BleDetail &&
        (d.detail as BleDetail).connectable &&
        (d.detail as BleDetail).rssi > -75 &&
        (d.name?.startsWith('PRN-') ?? false),
  ).first;

  final ch = await ALLBlueBle.open(BleEndpoint(
    deviceId: peripheral.id,
    profile: BleProfile.ivtFf00,
    writeMode: WriteMode.ivtFf03,
    connectTimeout: const Duration(seconds: 10),
  ));

  // Track A push watcher runs alongside Track B readExact() without stealing bytes
  final sub = ch.watch().listen((chunk) {
    print('Telemetry notification: ${chunk.length} B');
  });

  try {
    await ch.clearReadBuffer();
    // Large buffers are sliced to negotiated MTU and paced by FF03 credits + OS queue readiness
    await ch.write(rasterPayload);
    final ack = await ch.readExact(4, timeout: const Duration(seconds: 3));
    print('ACK: $ack (negotiated maxPacketSize: ${ch.maxPacketSize} B)');
  } finally {
    await sub.cancel();
    await ch.close();
  }
}
```

### 2. Custom GATT UUIDs & `WriteMode.customFlow`

```dart
import 'dart:typed_data';
import 'package:allblue_ble/allblue_ble.dart';

Future<void> openCustomGatt(String deviceId, Uint8List firmwareImage) async {
  final ch = await ALLBlueBle.open(BleEndpoint(
    deviceId: deviceId,
    profile: BleProfile.custom,
    serviceUuid: BleGattProfileUuids.nusService,
    writeUuid: BleGattProfileUuids.nusWrite,
    notifyUuid: BleGattProfileUuids.nusNotify,
    flowUuid: '6e400004-b5a3-f393-e0a9-e50e24dcca9e',
    writeWithResponse: false,
    writeMode: WriteMode.customFlow,
    customFlow: CustomFlowConfig(
      initialCredits: 6,
      initialMtu: 180,
      parsePacket: (pkt) => pkt.length >= 4 && pkt[0] == 0xAA
          ? FlowDecision(creditDelta: pkt[1], newMtu: (pkt[2] << 8) | pkt[3])
          : const FlowDecision(),
    ),
  ));

  await ch.write(firmwareImage, mode: WriteMode.customFlow);
  await ch.close();
}
```

---

## Public API Reference

### `ALLBlueBle` & `BleGattProfileUuids`

| Symbol | Signature / Value | Notes |
| :--- | :--- | :--- |
| `ALLBlueBle.open` | `Future<ALLBlueChannel> open(BleEndpoint endpoint)` | Opens a BLE GATT channel via the active `ALLBlue` runtime. |
| `ALLBlueBle.devices` | `Future<List<ALLBlueDevice>> devices({DeviceFilter? filter})` | Snapshot of connected / cached BLE peripherals. |
| `ALLBlueBle.discover` | `Stream<ALLBlueDevice> discover({DeviceFilter? filter, int queueCapacity = 256})` | Live BLE advertisement stream (`BleDetail`: `rssi`, `connectable`, `serviceUuids`, `manufacturerData`). |
| `BleGattProfileUuids` | `ivtService` / `ivtNotify` / `ivtWrite` / `ivtFlow` · `fscService` / `fscWrite` / `fscNotify` · `nusService` / `nusWrite` / `nusNotify` | Canonical 128-bit GATT UUID constants. |

### `BleEndpoint` Parameters

| Parameter | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `deviceId` | `String` | *(required)* | MAC address (`AA:BB:CC:DD:EE:FF`), CoreBluetooth peripheral UUID, or Web Bluetooth ID. |
| `profile` | `BleProfile` | `BleProfile.auto` | `auto (0)`, `ivtFf00 (1)`, `fscUart (2)`, or `custom (1000)`. |
| `serviceUuid` | `String?` | `null` | Primary GATT service UUID (required when `profile == BleProfile.custom`). |
| `writeUuid` | `String?` | `null` | Outbound GATT write characteristic UUID. |
| `notifyUuid` | `String?` | `null` | Optional inbound notify/indicate characteristic UUID. |
| `flowUuid` | `String?` | `null` | Optional dedicated flow-control characteristic UUID. |
| `writeWithResponse` | `bool?` | `null` | `null` = auto (`WithoutResponse` preferred), `false` = without response, `true` = with response. |
| `writeMode` | `WriteMode` | `WriteMode.defaultMode` | `defaultMode`, `singlePacket`, `chunked`, `ivtFf03`, or `customFlow`. |
| `overrideChunkSize` | `int` | `0` | Upper bound per slice in bytes (`0` uses negotiated dynamic MTU). |
| `customFlow` | `CustomFlowConfig?` | `null` | Credit/MTU parser used when `writeMode == WriteMode.customFlow`. |
| `connectTimeout` | `Duration` | `10s` | GATT connection + service discovery timeout. |
| `ringCapacity` | `int` | `0` | Track B ring-buffer capacity (`0` uses core default capacity). |

---

## Standalone Flutter Web (`navigator.bluetooth` + WASM)

If you use the [`allblue`](https://pub.dev/packages/allblue) umbrella package, Web Bluetooth + `allblue_wasm.wasm` is configured automatically. When using `allblue_ble` **standalone** on Flutter Web, instantiate the WASM ABI once and register `BleWebDriver`:

```dart
import 'dart:typed_data';
import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart' show ALLBlue;

Future<void> initStandaloneBleWeb(Uint8List wasmBytes) async {
  final wasm = await loadBleWasmAbi(wasmBytes);
  ALLBlue.registerRuntime(createBrowserBleWebDriver(wasm));
}
```

- **Chooser Fallback & User Gesture**: On Web Bluetooth, `ALLBlueBle.open(endpoint)` first checks `navigator.bluetooth.getDevices()` for a previously granted `deviceId`; if not yet granted, it automatically invokes `navigator.bluetooth.requestDevice(...)` (which must be triggered from a user gesture such as a button tap in a secure `https://` or `localhost` context).

---

## Platform Setup & Permissions

| Platform | Native Stack | Required App Configuration |
| :--- | :--- | :--- |
| **Android** | Android BLE scanner and GATT | Add `allblue_flutter` to register the Android host. Declare and request Bluetooth scan and connect permissions, plus location permission on Android 11 and older. |
| **iOS** | `CoreBluetooth` (`io.allblue.ble` serial GCD queue + `canSendWriteWithoutResponse`) | Add `NSBluetoothAlwaysUsageDescription` to `ios/Runner/Info.plist`.  |
| **macOS** | `CoreBluetooth` (`ALLBlue.xcframework`) | Add `NSBluetoothAlwaysUsageDescription` to `macos/Runner/Info.plist` and `<key>com.apple.security.device.bluetooth</key><true/>` to `DebugProfile.entitlements` & `Release.entitlements`. |
| **Windows** | WinRT `BluetoothLEDevice` + `GattSession` (`MaxPduSizeChanged`) | Windows 10 (1809+) or Windows 11 with Bluetooth radio enabled; no driver installation required. |
| **Linux** | BlueZ D-Bus (`AcquireWrite` / `AcquireNotify` `SOCK_SEQPACKET` fast path) | Running `bluetoothd` service (`bluez` package) and D-Bus access to `org.bluez`. |
| **Web** | `navigator.bluetooth` + `allblue_wasm.wasm` | Chromium-based browser over `https://` or `http://localhost` + user gesture for initial chooser. |

### Native Binary Build Variables (`hook/build.dart`)

Native builds resolve `liballblue` via `allblue_core/hook/build.dart` (`ALLBLUE_LIB_DIR` -> `ALLBLUE_BUILD_FROM_SOURCE=1` -> `ALLBLUE_CACHE_DIR` -> `ALLBLUE_MIRROR_URL`, with `ALLBLUE_OFFLINE=1` air-gapped guard).

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

Use the platform ID from `device.toEndpoint()` to reopen a discovered device.
The display name can differ from `BleDetail.localName`. An observed radio
address is optional. For example, an Apple peripheral UUID remains an ID.
Native discovery preserves every manufacturer frame in order, even when a
company ID repeats. Service and manufacturer payloads are read-only copies.
`txPowerDbm` is null when the advertisement omits TX power.

```dart
for (final device in await ALLBlueBle.devices()) {
  final detail = device.detail as BleDetail;
  showAdvertisement(device.name, detail.localName, detail.address,
      detail.manufacturerData, detail.serviceData, detail.txPowerDbm);
}
```

Read adapter state without opening a chooser, and cancel the subscription when
the UI is disposed. A browser can report denied permission. Web Bluetooth does
not expose physical radio power, a physical address, negotiated ATT MTU, or an
MTU setter. Browsers exposing `watchAdvertisements` can stream observations
from granted devices; the browser manufacturer map contains one value per
company ID.

```dart
final initial = await ALLBlueBle.adapterState();
final stateChanges = ALLBlueBle.watchAdapterState().listen(showAdapterState);
final channel = await ALLBlue.open(BleEndpoint(
  deviceId: selectedId,
  profileCandidates: const [
    BleProfileCandidate(service: BleUuidMatch.exact('ff00'), write: BleUuidMatch.exact('ff02'),
      notify: BleUuidMatch.exact('ff01'), flow: BleUuidMatch.exact('ff03')),
    BleProfileCandidate(service: BleUuidMatch.prefix('0000fff0-'), write: BleUuidMatch.exact('fff1')),
  ],
  interChunkDelay: const Duration(milliseconds: 8),
));
try {
  if (channel is BleChannel) {
    final actual = await channel.profileInfo();
    final limits = await channel.mtu();
    final value = await channel.readCharacteristic(statusUuid, serviceUuid: statusServiceUuid);
    useStatus(initial, actual, limits, value);
  }
  await channel.write(payload);
} finally {
  await channel.close();
  await stateChanges.cancel();
}
```

Profile selection uses the first complete, unambiguous candidate with matching
properties. Prefix and glob selectors match canonical UUIDs. Web Bluetooth
enumerates services granted to the page. A wildcard does not grant access to
additional services in the system chooser. The default inter-chunk delay is zero.
An IVT endpoint starts with zero credits. Set `writeStallTimeout` to bound a
credit wait and `ivtFallbackOnCreditTimeout` to opt into sending the remaining
suffix without credits. Physical FF03 measurements are tracked in issue #202.

Use the selected service's characteristic override when a device has a second
write target. The optional response mode applies to this write only. A
targeted write shares the channel queue and its cancellation cutoff, including
the time spent waiting for a worker or browser characteristic lookup.

```dart
final report = await channel.writeCharacteristicReport(payload,
    characteristicUuid: 'ff02', withResponse: true, onSubmitted: showSubmitted);
showWriteResult(report.confirmation, report.confirmedBytes);
```

BlueZ command writes can observe submission. An acknowledged BlueZ request
reports the peer response on completion. Web Bluetooth reports submission
when the browser accepts its write call and uses the selected property's
confirmation level.
