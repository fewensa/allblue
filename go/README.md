![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# github.com/fewensa/allblue/go

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.0-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Go io.ReadWriteCloser)**: Idiomatic Go `io.ReadWriteCloser` + `context.Context` + `SetDeadline` over BLE, Classic, USB, Serial, and `go/hid`.

Go SDK for ALLBlue (`go get github.com/fewensa/allblue/go@v0.1.0`) including `cmd/allblue-setup` for verified SHA-256 native library staging.

## Installation

```sh
go get github.com/fewensa/allblue/go@v0.1.0
```

## Key Capabilities

- Implements standard `io.ReadWriteCloser`, `ReadExact`, `Watch(ctx)`, and `os.ErrDeadlineExceeded` deadlines.

## Quick Start

```go
ch, err := allblue.Open(ctx, serial.Endpoint{Path: "/dev/ttyUSB0", BaudRate: 115200})
if err != nil {
    return err
}
defer ch.Close()
_, err = ch.Write([]byte("AT\r\n"))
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
