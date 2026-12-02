![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Dart & Flutter Umbrella)**: All four hardware currents — BLE, Classic SPP/MFi, USB, and Serial — unified for Android, iOS, macOS, Windows, Linux, and Flutter Web.

Unified Dart & Flutter SDK for BLE, Bluetooth Classic, USB, and Serial/UART backed by `liballblue` Native Assets and `allblue_wasm.wasm` on Web.

## The Four Seas of ALLBlue

Inspired by the legendary sea where creatures from all four oceans swim together, **ALLBlue** unifies four fundamentally different physical transports behind a single two-stage contract — protocol-specific addressing on `open(endpoint)`, followed by one identical bidirectional `ALLBlueChannel`:

| Marine Codename | Hardware Bus | Physical Nature | Modular Packages |
| :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | Agile low-energy radio bursts, dynamic MTU slicing & `IvtFf03` credit surfing | `allblue-ble` · `allblue_ble` · `@allbluex/web` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | Sustained "Blue-tooth" cruiser over RFCOMM sockets & Apple MFi `ExternalAccessory` | `allblue-classic` · `allblue_classic` |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | Suction-pad plug-and-attach — driverless Windows `usbprint.sys` / `WinUSB` & WebUSB | `allblue-usb` · `allblue_usb` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | Sinuous copper line firing 8-bit clean TX/RX square-wave pulses (`termios` / Win32 COM / Web Serial) | `allblue-serial` · `allblue_serial` |
| **Anglerfish** *(Companion)* | **HID** *(Discrete Reports)* | Flashes framed `[Report ID + Payload]` packets in a standalone sibling library | `allblue-hid` · `allblue_hid` · `@allbluex/hid` · `ALLBlue.Hid` |

## Installation

```sh
flutter pub add allblue
# Pure Dart CLI / server:
dart pub add allblue
```

## Key Capabilities

- Works across all 6 Flutter platforms including out-of-the-box Flutter Web (`CompositeWebRuntime` + bundled `37 KiB` WASM).
- Worker-isolate FFI + doorbell streams ensure zero UI frame jank.
- `ch.watch()` (`Stream<Uint8List>`) and `ch.readExact()` (`Future<Uint8List>`) run concurrently without stealing bytes.

## Quick Start

```dart
import 'dart:typed_data';
import 'package:allblue/allblue.dart';

final ch = await ALLBlue.open(
  const BleEndpoint(deviceId: 'AA:BB:CC:DD:EE:FF', writeMode: WriteMode.ivtFf03),
);
final sub = ch.watch().listen((pkt) => print('Push: ${pkt.length} B'));
await ch.write(Uint8List.fromList([0x10, 0x04, 0x01]));
final ack = await ch.readExact(4, timeout: const Duration(seconds: 2));
await sub.cancel();
await ch.close();
```

## Architecture & Packet Flow

```text
Inbound RX  ---> [ Broadcast-Tee ] ---> Track A: watch() / watchState() (independent push wire-taps)
                        |
                        +-------------> Track B: read() / readExact() / tryRead() / clearReadBuffer()

Outbound TX <--- [   WriteMode   ] <--- Default (0) | SinglePacket (1) | Chunked (2) | IvtFf03 (3) | CustomFlow (1000)
```

## Supported Transports & Platforms

| Transport | Windows | macOS | Linux | iOS | Android | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ D-Bus | CoreBluetooth | BluetoothGatt | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | IOBluetooth / EA | BlueZ RFCOMM | ExternalAccessory (MFi) | BluetoothSocket | — |
| **USB** *(Bulk / Vendor / Printer)* | UsbPrint + WinUSB + libusb | IOKit + libusb | usbfs + libusb | — | USB Host (OTG) | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 Overlapped COM | POSIX termios | POSIX termios | — | USB-Serial OTG | Web Serial |
| **HID** *(Standalone `allblue-hid`)* | Win32 HidD + BT | IOHIDManager | hidraw / uhid | — | HidHost + USB | WebHID |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
