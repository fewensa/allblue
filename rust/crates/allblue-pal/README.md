![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-pal

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Deep-Sea Reef Foundation**: Minimal OS platform interop layer isolating native syscalls so upper ALLBlue crates stay `#![forbid(unsafe_code)]`.

Internal OS abstraction crate providing Win32 Overlapped/CancelIoEx helpers, BlueZ D-Bus sockets, Apple ObjC2 wrappers, and raw JNI vtable bindings.

## Installation

```sh
cargo add allblue-pal
```

## Key Capabilities

- Zero `jni-rs` bloat on Android (`221 KiB` full `arm64` `.so`).
- Used internally by `allblue-*` transport crates; applications should depend on `allblue` or `allblue-hid`.

## Quick Start

```rust
// Consumed internally by allblue-{ble,classic,usb,serial,hid}.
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
