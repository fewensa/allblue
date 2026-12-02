![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue & ALLBlueHid (Swift 6)

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Apple & Linux SwiftPM)**: Swift 6 `Sendable` `async/await` & `AsyncThrowingStream` SDK for iOS 14+, macOS 12+, and Linux.

Swift Package Manager SDK distributing SHA-256 pinned 5-slice Apple XCFrameworks (`ALLBlue` & `ALLBlueHid`) with bundled `PrivacyInfo.xcprivacy`.

## Installation

```sh
.package(url: "https://github.com/fewensa/allblue-swift.git", from: "0.1.0")
```

## Key Capabilities

- Supports iOS/macOS CoreBluetooth BLE, Apple MFi `ExternalAccessory` Classic BT, macOS IOKit USB, Serial, and `ALLBlueHid`.

## Quick Start

```swift
import ALLBlue
import Foundation

let ch = try await ALLBlue.open(.ble(deviceId: "AA:BB:CC:DD:EE:FF", writeMode: .ivtFf03))
defer { ch.close() }
try await ch.write(Data([0x10, 0x04, 0x01]))
let ack = try await ch.readExact(length: 4, timeout: 2.0)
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
