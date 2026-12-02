![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-ble

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Flying Fish (BLE GATT)**: Skims across GATT radio waves in agile low-energy bursts with automatic MTU slicing and IVT FF03 credit flow.

Cross-platform BLE GATT Central backend for ALLBlue (Windows WinRT, macOS/iOS CoreBluetooth, Linux BlueZ D-Bus, Android GATT).

## Installation

```sh
cargo add allblue-ble
```

## Key Capabilities

- Built-in BLE UART profile resolution (`BleProfile::Auto`, `IvtFf00`, `FscUart`, `Custom = 1000`).
- Automatic fallback from `WriteMode::IvtFf03` to dynamic MTU `Chunked` mode when `FF03` is absent.

## Quick Start

```rust
use allblue::{ALLBlue, BleProfile, Endpoint, WriteMode, ble::BleEndpoint};

let ep = BleEndpoint::new("AA:BB:CC:DD:EE:FF")
    .with_profile(BleProfile::Auto)
    .with_write_mode(WriteMode::IvtFf03);
let ch = ALLBlue::open(Endpoint::Ble(ep))?;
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
