![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue Zig SDK

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Zig 0.14+)**: Idiomatic Zig `0.14+` error unions, `std.io.GenericReader`/`GenericWriter`, and explicit allocator discipline.

Zig `0.14+` SDK (`build.zig.zon`) wrapping `liballblue` and `liballblue_hid`.

## Installation

```sh
zig fetch --save https://github.com/fewensa/allblue/archive/refs/tags/v0.1.0.tar.gz
```

## Key Capabilities

- Zero hidden allocations; exposes idiomatic `reader()` / `writer()` adapters and `deinit()` cleanup.

## Quick Start

```zig
const allblue = @import("allblue");
var ch = try allblue.ALLBlue.open(.{ .usb = .{ .vid = 0x0FE6, .pid = 0x811E } });
defer ch.close();
try ch.write(&.{ 0x10, 0x04, 0x01 }, .default);
```

## Architecture & Packet Flow

```mermaid
flowchart LR
    HW["Hardware Endpoint<br/>BLE · Classic · USB · Serial"]
    TEE(("Broadcast<br/>Tee"))
    TA["Track A · Push Wire-Taps<br/>watch() · watchState()<br/>Never steals bytes from pull reads"]
    TB["Track B · Pull Ring Buffer<br/>read() · readExact() · tryRead()<br/>clearReadBuffer() leaves Track A intact"]
    TX["Outbound WriteMode Engine<br/>Default (0) · SinglePacket (1) · Chunked (2)<br/>IvtFf03 (3) · CustomFlow (1000)"]

    HW -- "Inbound RX" --> TEE
    TEE --> TA
    TEE --> TB
    TX -- "Framed TX" --> HW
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
