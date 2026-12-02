![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/hid

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Anglerfish (Node.js N-API + Browser WebHID)**: Standalone discrete HID report SDK across Node.js native HID and Browser `navigator.hid`.

Standalone TypeScript/JavaScript HID package with 6-platform N-API v8 prebuilds and WebHID conditional exports.

## Installation

```sh
npm install @allbluex/hid
```

## Key Capabilities

- Explicit `reportId` (`0x00..=0xFF`) across `writeOutputReport`, `readInputReport`, `sendFeatureReport`, `getFeatureReport`, and `watchInputReports`.

## Quick Start

```ts
import { ALLBlueHidDevice } from "@allbluex/hid";

const [info] = await ALLBlueHidDevice.devices({ vendorId: 0x0483 });
await using hid = await ALLBlueHidDevice.open(info);
await hid.writeOutputReport(0x02, Uint8Array.of(0x00, 0x07));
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
