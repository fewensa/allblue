![ALLBlue — Where All Four Seas of Hardware I/O Meet](docs/assets/allblue-banner.jpg)

# ALLBlue

**Where all four seas of hardware I/O meet in one stream — BLE, Bluetooth Classic (SPP / MFi), USB, and Serial across every OS, browser, and 10 programming languages.**

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](LICENSE)
[![Transports](https://img.shields.io/badge/Transports-BLE%20%7C%20Classic%20%7C%20USB%20%7C%20Serial%20%7C%20HID-0a7ea4)](#supported-transports--platforms)
[![SDKs](https://img.shields.io/badge/10%20Peer%20SDKs-Rust%20%7C%20C%2B%2B%20%7C%20Dart%20%7C%20Go%20%7C%20Python%20%7C%20TS%20%7C%20JVM%20%7C%20Zig%20%7C%20.NET%20%7C%20Swift-4b5563)](#ten-peer-language-sdks)

---

## The Four Seas of ALLBlue

Inspired by the legendary sea where creatures from all four oceans swim together, **ALLBlue** unifies four fundamentally different physical transports behind a single two-stage contract — protocol-specific addressing on `open(endpoint)`, followed by one identical bidirectional `ALLBlueChannel`:

| Marine Codename | Hardware Bus | Physical Nature | Modular Packages |
| :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | Agile low-energy radio bursts, dynamic MTU slicing & `IvtFf03` credit surfing | `allblue-ble` · `allblue_ble` · `@allbluex/web` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | Sustained "Blue-tooth" cruiser over RFCOMM sockets & Apple MFi `ExternalAccessory` | `allblue-classic` · `allblue_classic` |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | Suction-pad plug-and-attach — driverless Windows `usbprint.sys` / `WinUSB` & WebUSB | `allblue-usb` · `allblue_usb` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | Sinuous copper line firing 8-bit clean TX/RX square-wave pulses (`termios` / Win32 COM / Web Serial) | `allblue-serial` · `allblue_serial` |
| **Anglerfish** *(Companion)* | **HID** *(Discrete Reports)* | Flashes framed `[Report ID + Payload]` packets in a standalone sibling library | `allblue-hid` · `allblue_hid` · `@allbluex/hid` · `ALLBlue.Hid` |

---

## Architecture & Packet Flow

**ALLBlue** replaces fragmented per-OS hardware stacks with a zero-Tokio, `#![forbid(unsafe_code)]` Rust core exposed over a minimal C11 ABI (`allblue.h` / `allblue_hid.h`) and a `37 KiB` WebAssembly state machine (`allblue-wasm`):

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

### Broadcast-Tee Dual-Track Channel (`ALLBlueChannel`)

Every SDK exposes the same **3-method entrypoint** (`open`, `devices`, `discover`) and **11-member `ALLBlueChannel`**. Inbound hardware frames are split through a **Broadcast-Tee** so push subscribers (`watch()`) and pull readers (`read()` / `readExact()`) never steal bytes from one another:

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

- **Zero-Tokio, Slim Footprint**: Linux `x86_64` full 4-transport `.so` is **`421 KiB`** (`220 KiB` gzip); Android `arm64` `.so` is **`221 KiB`** (`126 KiB` gzip); Browser `allblue_wasm.wasm` is **`37 KiB`**.
- **Pluggable Flow Control**: `Default (0)`, `SinglePacket (1)`, `Chunked (2)` dynamic MTU slicing, built-in `IvtFf03 (3)` credit/MTU negotiation (with automatic `Chunked` fallback when `FF03` is absent), and synchronous `CustomFlow (1000)` user parsers.
- **Driverless Windows USB**: Automatic triple-probe (`usbprint.sys` `FILE_FLAG_OVERLAPPED` pipe -> native `WinUSB` -> `libusb`) without replacing inbox drivers.
- **Standalone HID (`allblue-hid`)**: Discrete `Output`, `Input`, and `Feature` reports with explicit `reportId` (`0x00..=0xFF`) live in an independent sibling package so packet devices never pollute byte streams.

---

## Supported Transports & Platforms

| Transport | Windows | macOS | Linux | iOS | Android | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ D-Bus | CoreBluetooth | BluetoothGatt | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | IOBluetooth / EA | BlueZ RFCOMM | ExternalAccessory (MFi) | BluetoothSocket | — |
| **USB** *(Bulk / Vendor / Printer)* | UsbPrint + WinUSB + libusb | IOKit + libusb | usbfs + libusb | — | USB Host (OTG) | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 Overlapped COM | POSIX termios | POSIX termios | — | USB-Serial OTG | Web Serial |
| **HID** *(Standalone `allblue-hid`)* | Win32 HidD + BT | IOHIDManager | hidraw / uhid | — | HidHost + USB | WebHID |

---

## Ten Peer Language SDKs

| Language | Directory | Package Coordinates | Idiomatic Surface |
| :--- | :--- | :--- | :--- |
| **Rust** | [`rust/`](rust/) | crates.io: `allblue`, `allblue-*`, `allblue-hid` | Safe `Channel`, `StdIoChannel`, optional `futures-core` `AsyncChannel` |
| **TypeScript / JS** | [`ts/`](ts/) | npm: `allbluex`, `@allbluex/{core,node,web,hid}` | `await using`, Web `ReadableStream`, 6-OS N-API v8 prebuilds + Browser WASM |
| **Dart / Flutter** | [`dart/`](dart/) | pub.dev: `allblue`, `allblue_*`, `allblue_hid` | `Stream<Uint8List>` + `Future` (`dart:ffi` Native Assets & Flutter Web) |
| **Python** | [`python/`](python/) | PyPI: `allblue`, `allblue-hid` | Sync `with` + `asyncio` (`open_async`), 7-platform prebuilt wheels |
| **C# / .NET** | [`dotnet/`](dotnet/) | NuGet: `ALLBlue`, `ALLBlue.Hid` | `.NET 8+` NativeAOT `LibraryImport`, `IAsyncDisposable`, `IAsyncEnumerable` |
| **Go** | [`go/`](go/) | `github.com/fewensa/allblue/go` (`@v0.1.0`) | Standard `io.ReadWriteCloser` + `context.Context` + `SetDeadline` |
| **Swift** | [`swift/`](swift/) | SwiftPM: `https://github.com/fewensa/allblue-swift.git` | Swift 6 `Sendable` `async/await` + `AsyncThrowingStream` (iOS 14+ / macOS 12+ / Linux) |
| **C / C++** | [`c/`](c/) | CMake / `pkg-config` / GitHub Release archives | Pure C11 `allblue.h` + header-only C++17 RAII `allblue.hpp` |
| **Java / Kotlin** | [`jvm/`](jvm/) | GitHub Releases: 4-ABI Android `.aar` & Desktop JNI | Zero-dep Java 11 `AutoCloseable` + Kotlin `Flow` |
| **Zig** | [`zig/`](zig/) | `build.zig.zon` (Zig `0.14+`) | Zig error unions, `reader()` / `writer()`, explicit allocators |

---

## Quick-Start Examples

### Rust (`allblue`)

```rust
use std::time::Duration;
use allblue::{ALLBlue, Endpoint, WriteMode, usb::UsbEndpoint};

let ch = ALLBlue::open(Endpoint::Usb(UsbEndpoint::default_for(0x0FE6, 0x811E)))?;
ch.write(&payload, WriteMode::Default)?;
let mut ack = [0u8; 4];
ch.read_exact(&mut ack, Duration::from_secs(2))?;
ch.close()?;
```

### TypeScript / JavaScript (`allbluex`)

```ts
import { ALLBlue } from "allbluex";

await using ch = await ALLBlue.open({
  transport: "ble",
  deviceId: "AA:BB:CC:DD:EE:FF",
  writeMode: "ivtFf03",
});
await ch.write(payload);
const ack = await ch.readExact(4, { timeoutMs: 2000 });
```

### Dart / Flutter (`allblue`)

```dart
import 'dart:typed_data';
import 'package:allblue/allblue.dart';

final ch = await ALLBlue.open(const UsbEndpoint(vid: 0x0FE6, pid: 0x811E));
final sub = ch.watch().listen((chunk) => print('Push: ${chunk.length} B'));
await ch.write(Uint8List.fromList(payload));
final ack = await ch.readExact(4, timeout: const Duration(seconds: 2));
await sub.cancel();
await ch.close();
```

### Python (`allblue`)

```python
import allblue
from allblue import BleEndpoint, WriteMode

with allblue.open(BleEndpoint("AA:BB:CC:DD:EE:FF", write_mode=WriteMode.IVT_FF03)) as ch:
    ch.write(payload)
    ack = ch.read_exact(4, timeout=2.0)
```

### C# / .NET (`ALLBlue`)

```csharp
using Blue = AllBlue.ALLBlue;
using AllBlue.Endpoints;

await using var ch = await Blue.OpenAsync(new SerialEndpoint("/dev/ttyUSB0"));
await ch.WriteAsync(new byte[] { 0x41, 0x54, 0x0D });
var reply = await ch.ReadExactAsync(4, TimeSpan.FromSeconds(2));
```

### Go (`github.com/fewensa/allblue/go`)

```go
ch, err := allblue.Open(ctx, usb.Endpoint{VID: 0x0FE6, PID: 0x811E})
if err != nil {
    return err
}
defer ch.Close()
_, err = ch.Write(payload)
```

### Swift (`ALLBlue`)

```swift
import ALLBlue
import Foundation

let ch = try await ALLBlue.open(.serial(path: "/dev/ttyUSB0"))
defer { ch.close() }
try await ch.write(Data([0x41, 0x54, 0x0D]))
let reply = try await ch.readExact(length: 4, timeout: 2)
```

### C++17 (`c/`) & Zig (`zig/`) & Java (`jvm/`)

```cpp
#include <allblue/allblue.hpp>
auto ch = allblue::ALLBlue::open(allblue::UsbEndpoint(0x0FE6, 0x811E));
ch.write(payload.data(), payload.size(), allblue::WriteMode::Default);
auto reply = ch.read(64, std::chrono::seconds(2));
```

---

## Native Binary Resolution & Offline Builds

Non-Rust SDKs resolve `liballblue` and `liballblue_hid` in a strict 4-step order (`ALLBLUE_LIB_DIR` -> `ALLBLUE_BUILD_FROM_SOURCE=1` -> verified `ALLBLUE_CACHE_DIR` -> SHA-256-verified archive download):

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Absolute path to local prebuilt (`liballblue.so/.dylib`, `allblue.dll`) or Cargo `release-ffi` libraries (highest priority). |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds `allblue-ffi` / `allblue-hid-ffi` locally via Cargo (`CARGO_BUILD_JOBS=4`). |
| `ALLBLUE_MIRROR_URL` | Overrides the GitHub Releases base URL for corporate proxies or internal mirrors. |
| `ALLBLUE_OFFLINE=1` | Disables network downloads; requires `ALLBLUE_LIB_DIR`, source build, or a verified warm cache hit. |
| `ALLBLUE_CACHE_DIR` | Overrides the local SHA-256 verified binary cache directory. |

## License

Released under the [MIT License](LICENSE).
