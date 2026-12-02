![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-hid-ffi

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Anglerfish Harbor (HID C11 ABI v1)**: C11 shared and static library (`liballblue_hid` / `allblue_hid.h`) backing standalone HID SDKs across 9 languages.

Stable C11 FFI boundary for `allblue-hid` with non-blocking doorbell watchers for input reports and hotplug discovery.

## Installation

```sh
cargo build -p allblue-hid-ffi --profile release-ffi
```

## Key Capabilities

- Independent binary artifact (`liballblue_hid`) so byte-stream apps never pay for HID and HID apps never pay for BLE/USB/Serial.

## Quick Start

```c
#include <allblue/allblue_hid.h>
uint32_t v = allblue_hid_abi_version(); // 1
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
