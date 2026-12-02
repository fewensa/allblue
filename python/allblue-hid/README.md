![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-hid

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Anglerfish (Python Standalone HID)**: Discrete USB & Bluetooth HID report I/O for Python 3.9+ with bundled multi-arch native wheels.

Standalone Python HID report SDK (`Output`, `Input`, and `Feature` reports) supporting synchronous and `asyncio` workflows.

## Installation

```sh
pip install allblue-hid
```

## Key Capabilities

- Prebuilt wheels for Linux `manylinux2014`, macOS `universal2`, and Windows (`x64`/`arm64`/`x86`).

## Quick Start

```python
import allblue_hid
from allblue_hid import HidFilter

devs = allblue_hid.devices(HidFilter(vendor_id=0x0483))
with allblue_hid.open(devs[0]) as hid:
    hid.write_output_report(0x02, b"\x00\x07")
    rep = hid.read_input_report(64, timeout=1.0)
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
