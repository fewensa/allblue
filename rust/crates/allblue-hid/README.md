![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-hid

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Anglerfish (Standalone HID)**: Flashes discrete `[Report ID + Payload]` signals in its own standalone crate without muddying byte-stream channels.

Standalone `#![forbid(unsafe_code)]` cross-platform USB & Bluetooth HID report SDK (`Output`, `Input`, and `Feature` reports).

## Installation

```sh
cargo add allblue-hid
```

## Key Capabilities

- Explicit `report_id` parameter (`0x00` for unnumbered, `0x01..=0xFF` for numbered) across Win32 HidD, macOS IOHIDManager, Linux hidraw/uhid, and Android.

## Quick Start

```rust
use std::time::Duration;
use allblue_hid::{ALLBlueHidDevice, HidFilter};

let devs = ALLBlueHidDevice::devices(Some(HidFilter { vendor_id: Some(0x0483), ..Default::default() }))?;
let hid = ALLBlueHidDevice::open(&devs[0])?;
hid.write_output_report(0x02, &[0x00, 0x07])?;
let rep = hid.read_input_report(64, Duration::from_secs(1))?;
```

## Architecture & Packet Flow

```mermaid
flowchart TD
    SDK["10 Peer Top-Level Language SDKs<br/>rust/ · c/ · dart/ · go/ · python/ · ts/ · jvm/ · zig/ · dotnet/ · swift/"]
    FFI["allblue-ffi (C11 ABI v1) & allblue-wasm (37 KiB Browser Core)"]
    HIDFFI["allblue-hid-ffi (C11 ABI v1)"]
    BLE["allblue-ble<br/>(Flying Fish · BLE)"]
    CLS["allblue-classic<br/>(Sharktooth · SPP/MFi)"]
    USB["allblue-usb<br/>(Remora · Bulk/UsbPrint)"]
    SER["allblue-serial<br/>(Electric Eel · UART)"]
    HID["allblue-hid (#![forbid(unsafe)])<br/>(Anglerfish · Output / Input / Feature)"]
    CORE["allblue-core (#![forbid(unsafe_code)])<br/>Zero-Tokio Broadcast-Tee Engine & Pluggable Flow Control"]
    PAL["allblue-pal · OS-Native Drivers & W3C Browser Bridges<br/>WinRT · Winsock · UsbPrint/WinUSB · CoreBluetooth · MFi EA · BlueZ · usbfs · termios · JNI · Web APIs"]

    SDK --> FFI
    SDK --> HIDFFI
    FFI --> BLE & CLS & USB & SER
    HIDFFI --> HID
    BLE & CLS & USB & SER --> CORE
    CORE --> PAL
    HID --> PAL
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
