![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allbluex

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Node.js & Browser Umbrella)**: Isomorphic TypeScript/JavaScript entry to BLE, Bluetooth Classic, USB, and Serial across Node.js and Browsers.

Unified TypeScript & JavaScript SDK resolving `@allbluex/node` (6-platform prebuilt N-API v8 addons) in Node.js and `@allbluex/web` (`37 KiB` WASM + Web Bluetooth/WebUSB/WebSerial) in browsers.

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
npm install allbluex
# or
pnpm add allbluex
```

## Key Capabilities

- Ships prebuilt Node-API v8 `.node` binaries for Linux (`x64`/`arm64`), macOS (`arm64`/`x64`), and Windows (`x64`/`arm64`) — no `node-gyp` or CMake needed.
- Native `AsyncDisposable` (`await using`), Web `ReadableStream` wire-taps, and SLSA Provenance attestation.

## Quick Start

```ts
import { ALLBlue } from "allbluex";

await using ch = await ALLBlue.open({
  transport: "usb",
  vendorId: 0x0fe6,
  productId: 0x811e,
});
await ch.write(Uint8Array.of(0x10, 0x04, 0x01));
const ack = await ch.readExact(1, { timeoutMs: 2000 });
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
