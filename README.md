# ALLBlue

**One unified byte-stream interface for BLE, Bluetooth Classic (SPP / MFi), USB, and Serial — across every OS, browser, and programming language.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Transports](https://img.shields.io/badge/Transports-BLE%20%7C%20Classic%20%7C%20USB%20%7C%20Serial-0A7EA4)](#supported-transports--platforms)
[![Languages](https://img.shields.io/badge/SDKs-Dart%20%7C%20Rust%20%7C%20Go%20%7C%20Python%20%7C%20TS%20%7C%20JVM%20%7C%20C%2FC%2B%2B%20%7C%20.NET%20%7C%20Swift%20%7C%20Zig-4B5563)](#first-class-language-sdks)

---

## Overview

Communicating with physical hardware usually forces applications to maintain completely separate stacks for every transport and operating system: asynchronous GATT notifications for BLE, RFCOMM sockets or Apple MFi `ExternalAccessory` sessions for Classic Bluetooth, kernel pipes or `libusb` for USB, and `termios` or Win32 `COM` ports for Serial — repeated all over again for Web Bluetooth, WebUSB, and Web Serial.

**ALLBlue** unifies all byte-stream hardware transports behind a clean **two-stage architecture**:

1. **Stage 1 — Typed Endpoint Selection**: Pass transport-specific parameters only when describing *where* to connect (`BleEndpoint`, `ClassicEndpoint`, `UsbEndpoint`, or `SerialEndpoint`), or install only the modular transport package you need.
2. **Stage 2 — Unified `ALLBlueChannel`**: Once opened, every transport exposes the **exact same bidirectional byte-stream interface** (`write`, `read`, `readExact`, `tryRead`, `clearReadBuffer`, `watch` / `watchState`, `state`, and `close`), mapped onto each language's native I/O primitives.

---

## Key Capabilities

- **Dual-Track Broadcast-Tee Semantics**: Every transport normalizes hardware I/O so both pull-based reads (`read`, `readExact`, `tryRead`) and real-time push streams (`watch`, `watchState`) work simultaneously on BLE, Classic SPP/MFi, USB, and Serial without stealing bytes from each other.
- **Pluggable Write & Flow-Control Modes (`WriteMode`)**:
  - `Chunked` *(default)* — Automatic dynamic MTU / packet slicing paired with OS-native write-readiness backpressure.
  - `SinglePacket` — Strict 1-call-to-1-packet passthrough for callers managing framing manually.
  - `IvtFf03` & `CustomFlow` — Built-in `IVT FF03` token/MTU negotiation and user-defined custom credit flow-control callbacks backed by zero-spin condition variables.
- **Driverless Windows USB Out of the Box**: Automatic triple-backend probing on Windows (`usbprint.sys` direct `OVERLAPPED` bidirectional pipe → native `WinUSB` → `libusb` / `libusbK` / `UsbDk`), enabling full bidirectional USB printer and device I/O without replacing or modifying inbox Windows system drivers.
- **Native + Browser Parity**: First-class native backends for Windows, macOS, Linux, iOS, and Android alongside Web Bluetooth, WebUSB, and Web Serial in modern browsers.
- **Ultra-Slim Zero-Runtime Core**: Built on a memory-safe, runtime-free core (~250 KB per native slice) with **100% open-source native code** — no proprietary static blobs or legacy 32-bit helper DLLs.
- **Zero-Toolchain Install + Source Escape Hatch**: Language packages automatically fetch and SHA-256-verify prebuilt GitHub Release binaries on install, while setting `ALLBLUE_BUILD_FROM_SOURCE=1` builds everything locally from source.
- **Modular & Unpolluted Core**: Install the full `allblue` umbrella or individual transport packages (`ble`, `classic`, `usb`, `serial`). Packet/report devices (USB HID, Bluetooth HID, WebHID) live in the standalone **`allblue-hid`** companion package without polluting the byte-stream core.

---

## Supported Transports & Platforms

| Transport | Windows | macOS | Linux | iOS | Android | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ | CoreBluetooth | BluetoothGatt | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | IOBluetooth / EA | BlueZ RFCOMM | ExternalAccessory (MFi) | BluetoothSocket | — |
| **USB** *(Bulk / Vendor / Printer)* | UsbPrint + WinUSB + libusb | IOKit + libusb | usbfs + libusb | — | USB Host (OTG) | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 COM | POSIX termios | POSIX termios | — | USB-Serial OTG | Web Serial |
| **HID** *(Standalone `allblue-hid`)* | Win32 HidD + BT | IOHIDManager | hidraw / uhid | CoreBluetooth | HidHost + USB | WebHID |

---

## First-Class Language SDKs

Every language lives as a peer top-level project inside this repository and adapts `ALLBlueChannel` to that ecosystem's native idioms:

| Ecosystem | Directory | Idiomatic Channel Surface | Package Distribution |
| :--- | :--- | :--- | :--- |
| **Dart / Flutter** | `dart/` | `Stream<Uint8List>` + `Future` (`dart:ffi` Native Assets & Web) | pub.dev (`allblue`, `allblue_*`) |
| **Rust** | `rust/` | Safe `Channel` + optional `futures-core` `AsyncRead` / `AsyncWrite` | crates.io (`allblue`, `allblue-*`) |
| **Go** | `go/` | Standard `io.ReadWriteCloser` + `context.Context` + deadlines | `github.com/fewensa/allblue/go` |
| **Python** | `python/` | Idiomatic sync `with` context manager + `asyncio` streams | PyPI (`allblue`, ABI3 wheels) |
| **TypeScript / JS** | `ts/` | Web `ReadableStream` / `WritableStream` + `AsyncDisposable` | npm (`allblue`, `@allblue/*`) |
| **Java / Kotlin** | `jvm/` | Zero-dep Java 11 `AutoCloseable` (`.jar` / Android `.aar`) + Kotlin `Flow` | Maven Central (`io.allblue:*`) |
| **C / C++** | `c/` | Pure C11 `allblue.h` + header-only C++17 RAII `allblue.hpp` | CMake / pkg-config / Release |
| **C# / .NET** | `dotnet/` | `System.IO.Stream` + `IAsyncDisposable` (`.NET 8+` `LibraryImport`) | NuGet (`ALLBlue`) |
| **Swift** | `swift/` | `Sendable` `async/await` + `AsyncThrowingStream` | Swift Package Manager |
| **Zig** | `zig/` | Error unions + `std.Io.Reader` / `std.Io.Writer` | `build.zig.zon` |

---

## Quick Look

### Dart / Flutter

```dart
import 'package:allblue/allblue.dart';

final channel = await ALLBlue.open(
  const UsbEndpoint(vid: 0x0FE6, pid: 0x811E), // Auto-probes UsbPrint -> WinUSB -> libusb on Windows
);

channel.watch().listen((chunk) => print('Push: ${chunk.length} B'));
await channel.write(payload);
final ack = await channel.readExact(4, timeout: const Duration(seconds: 2));
await channel.close();
```

### Go

```go
ch, err := allblue.Open(ctx, usb.Endpoint{VID: 0x0FE6, PID: 0x811E})
if err != nil {
	return err
}
defer ch.Close()

// ALLBlueChannel implements standard io.ReadWriteCloser + Watch(ctx)
if _, err := ch.Write(payload); err != nil {
	return err
}
err = ch.ReadExact(ackBuf)
```

### Python (Sync & Async Unified `watch()`)

```python
import allblue
from allblue import BleEndpoint, WriteMode

with allblue.open(BleEndpoint(device_id="AA:BB:CC:DD:EE:FF", write_mode=WriteMode.IVT_FF03)) as ch:
    ch.write(payload)
    ack = ch.read_exact(4, timeout=2.0)

    for chunk in ch.watch():  # Same ch.watch() also supports `async for chunk in ch.watch():`
        print("Push:", chunk.hex())
```

### TypeScript (Node.js & Browser Web)

```ts
import { ALLBlue } from "allblue";

await using ch = await ALLBlue.open({
  transport: "ble",
  deviceId: "AA:BB:CC:DD:EE:FF",
  writeMode: "chunked",
});

await ch.write(payload);
const ack = await ch.readExact(4, { timeoutMs: 2000 });
```

### Rust (Sync `Iterator` & Async `Stream` on One `watch()`)

```rust
use allblue::{ALLBlue, Endpoint, UsbEndpoint};

let ch = ALLBlue::open(Endpoint::Usb(UsbEndpoint::new(0x0FE6, 0x811E)))?;
ch.write(&payload, None)?;
ch.read_exact(&mut ack, Duration::from_secs(2))?;

for chunk in ch.watch() { // Also implements futures_core::Stream for `.next().await`
    println!("Push: {} B", chunk.len());
}
ch.close()?;
```

---

## Binary Distribution & Building from Source

By default, every language SDK resolves precompiled native libraries published on [GitHub Releases](https://github.com/fewensa/allblue/releases) for the exact package version, verifies the artifact's **SHA-256 checksum**, and caches it locally under `~/.cache/allblue/`. No local Rust or C toolchain is required for end users.

| Environment Variable | Purpose |
| :--- | :--- |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Disables binary downloads and compiles native artifacts locally from source. |
| `ALLBLUE_MIRROR_URL` | Overrides the base release download URL for corporate proxies or offline mirrors. |
| `ALLBLUE_CACHE_DIR` | Customizes the local verified binary cache directory. |

---

## Architecture & RFCs

Detailed design specifications for the core state machine, hardware transport backends, binary slimming pipeline, and every language SDK are tracked as RFC issues in [GitHub Issues](https://github.com/fewensa/allblue/issues).

## License

Released under the [MIT License](LICENSE).
