![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_hid

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Anglerfish (Flutter Native & WebHID)**: Standalone discrete HID report SDK (`Output`, `Input`, `Feature`) across Desktop, Android, and Flutter Web (`navigator.hid`).

Standalone Dart & Flutter HID package backed by `liballblue_hid` Native Assets and `dart:js_interop` WebHID.

## Installation

```sh
flutter pub add allblue_hid
```

## Key Capabilities

- Explicit `reportId` handling (`0x00..=0xFF`), `watchInputReports()`, and `clearReadBuffer()`.

## Quick Start

```dart
import 'dart:typed_data';
import 'package:allblue_hid/allblue_hid.dart';

final devs = await ALLBlueHidDevice.devices(const HidFilter(vendorId: 0x0483));
final hid = await ALLBlueHidDevice.open(devs.first);
await hid.writeOutputReport(0x02, Uint8List.fromList([0x00, 0x07]));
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
