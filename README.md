![ALLBlue — Where All Four Seas of Hardware I/O Meet](docs/assets/allblue-banner.jpg)

# ALLBlue

**Where all four seas of hardware I/O meet in one stream — Bluetooth Low Energy, Bluetooth Classic (SPP / MFi), USB, and Serial across every OS, browser, and 10 peer programming languages.**

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](rust/Cargo.toml)
[![Transports](https://img.shields.io/badge/Transports-BLE%20%7C%20Classic%20%7C%20USB%20%7C%20Serial%20%7C%20HID-0a7ea4)](#platform--capability-support)
[![SDKs](https://img.shields.io/badge/10%20Peer%20SDKs-Rust%20%7C%20C%2B%2B%20%7C%20Dart%20%7C%20Go%20%7C%20Python%20%7C%20TS%20%7C%20JVM%20%7C%20Zig%20%7C%20.NET%20%7C%20Swift-4b5563)](#ten-peer-language-sdks)

---

## The Four Seas of ALLBlue

Inspired by the legendary sea where creatures from all four oceans swim together, **ALLBlue** unifies four physical hardware buses behind one two-stage contract — protocol-typed endpoint addressing on `open(endpoint)`, followed by a single bidirectional `ALLBlueChannel`:

| Marine Codename | Hardware Bus | Physical Nature | Modular Packages |
| :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | Agile low-energy radio bursts, dynamic `ATT_MTU - 3` slicing & `IvtFf03` credit flow | `allblue-ble` · `allblue_ble` · `@allbluex/web` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | Sustained BR/EDR cruiser over RFCOMM sockets & Apple MFi `ExternalAccessory` | `allblue-classic` · `allblue_classic` |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | Suction-pad plug-and-attach — driverless Windows `usbprint.sys` / `WinUSB` & WebUSB | `allblue-usb` · `allblue_usb` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | Sinuous copper line firing 8-bit clean TX/RX pulses (`termios` / Win32 `COM` / Web Serial) | `allblue-serial` · `allblue_serial` |
| **Anglerfish** *(Companion)* | **HID** *(Discrete Reports)* | Framed `[report_id + payload]` packets in an isolated sibling library (`allblue-hid`) | `allblue-hid` · `allblue_hid` · `@allbluex/hid` · `ALLBlue.Hid` |

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ | — |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | ✅ | — | — | — |
| **USB** *(Bulk / Vendor / Printer / WebUSB)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial / Web Serial)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid` / WebHID)* | ✅ | — | ✅ | ✅ | ✅ | ✅ |
| `devices` / `discover` *(Snapshot & Live Watch)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `open` / `close` *(Channel Lifecycle)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `write` *(`Default` / `Chunked` / `SinglePacket`)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `write` *(`IvtFf03` / `CustomFlow`)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `read` / `readExact` / `tryRead` / `clearReadBuffer` | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| `watch` / `watchState` *(Broadcast-Tee Push)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |

---

## Architecture & Core Guarantees

**ALLBlue** replaces fragmented per-OS hardware stacks with a runtime-free (zero-Tokio), `#![forbid(unsafe_code)]` Rust core exposed over an ISO C11 ABI ([`c/include/allblue/allblue.h`](c/include/allblue/allblue.h), [`c/include/allblue/allblue_hid.h`](c/include/allblue/allblue_hid.h)) and a lightweight WebAssembly state machine ([`rust/crates/allblue-wasm`](rust/crates/allblue-wasm)):

```mermaid
flowchart TD
    SDK["10 Peer Top-Level Language SDKs<br/>rust/ · c/ · dart/ · go/ · python/ · ts/ · jvm/ · zig/ · dotnet/ · swift/"]
    FFI["allblue-ffi (C11 ABI v1) & allblue-wasm (Browser Core)"]
    HIDFFI["allblue-hid-ffi (C11 ABI v1)"]
    BLE["allblue-ble<br/>(Flying Fish · BLE)"]
    CLS["allblue-classic<br/>(Sharktooth · SPP/MFi)"]
    USB["allblue-usb<br/>(Remora · Bulk/UsbPrint)"]
    SER["allblue-serial<br/>(Electric Eel · UART)"]
    HID["allblue-hid (#![forbid(unsafe_code)])<br/>(Anglerfish · Output / Input / Feature)"]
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

Every SDK exposes the same **3-method entrypoint** (`open`, `devices`, `discover`) and **11-member `ALLBlueChannel`** (`state`, `maxPacketSize`, `write`, `read`, `readExact`, `tryRead`, `clearReadBuffer`, `watch`, `watchState`, `setCustomFlow`, `close`). Inbound bytes are split through a **Broadcast-Tee** so push subscribers and pull readers never steal bytes from one another:

```mermaid
flowchart LR
    HW["Hardware Endpoint<br/>BLE · Classic · USB · Serial"]
    TEE(("Broadcast<br/>Tee"))
    TA["Track A · Push Wire-Taps<br/>watch() · watchState()<br/>Zero-copy fanout; never steals pull bytes"]
    TB["Track B · Pull Ring Buffer (64 KiB DropOldest)<br/>read() · readExact() · tryRead()<br/>clearReadBuffer() leaves Track A intact"]
    TX["Outbound WriteMode Engine<br/>Default (0) · SinglePacket (1) · Chunked (2)<br/>IvtFf03 (3) · CustomFlow (1000)"]

    HW -- "Inbound RX" --> TEE
    TEE --> TA
    TEE --> TB
    TX -- "Framed TX" --> HW
```

1. **Compile-Time Safe / Unsafe Firewall**: `allblue-core`, `allblue`, and `allblue-hid` enforce `#![forbid(unsafe_code)]`; OS syscalls and FFI pointers are isolated in `allblue-pal` and `*-ffi` with `unsafe_op_in_unsafe_fn = "deny"` and `clippy::unwrap_used = "deny"`.
2. **Zero-Tokio, Minimal Binary Footprint**: Compact native shared/static libraries (`--profile release-ffi`, dead-stripped symbol tables, raw `jni-sys` vtables) and a dependency-free `allblue_wasm.wasm` browser state machine with zero async runtime bloat.
3. **Pluggable Flow Control (`WriteMode`)**: `Default (0)`, `SinglePacket (1)`, `Chunked (2)` dynamic MTU slicing with OS queue backpressure, built-in `IvtFf03 (3)` credit/MTU negotiation (automatically falling back to `Chunked` when `0xFF03` is absent), and synchronous `CustomFlow (1000)` parsers.
4. **Driverless Windows USB**: `UsbBackend::Auto` probes inbox `usbprint.sys` (`FILE_FLAG_OVERLAPPED` pipe) -> native `WinUSB` -> optional `libusb` without replacing OS print-queue drivers.
5. **Isolated Discrete HID (`allblue-hid`)**: `Output`, `Input`, and `Feature` reports with explicit `report_id` (`0x00..=0xFF`) live in a zero-`allblue-core` companion package so packet-framed peripherals never corrupt byte streams.

### Native OS & Browser Backend Stacks

| Transport | Windows | macOS | Linux | iOS | Android | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ D-Bus | CoreBluetooth | BluetoothGatt | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | IOBluetooth / EA | BlueZ RFCOMM | ExternalAccessory (MFi) | BluetoothSocket | — |
| **USB** *(Bulk / Vendor / Printer)* | UsbPrint + WinUSB + libusb | IOKit + libusb | usbfs + libusb | — | USB Host (OTG FD) | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 Overlapped COM | POSIX termios | POSIX termios | — | USB-Serial OTG | Web Serial |
| **HID** *(Standalone `allblue-hid`)* | Win32 HidD + BT | IOHIDManager | hidraw / uhid | — | USB HID | WebHID |

---

## Ten Peer Language SDKs

Every ecosystem lives at the repository root as a first-class citizen:

| Language | Directory | Package Coordinates | Idiomatic Surface |
| :--- | :--- | :--- | :--- |
| **Rust** | [`rust/`](rust/) | crates.io: `allblue`, `allblue-*`, `allblue-hid` | `#![forbid(unsafe_code)]` `Channel`, `StdIoChannel`, optional `futures-core` `AsyncChannel` |
| **TypeScript / JS** | [`ts/`](ts/) | npm: `allbluex`, `@allbluex/{core,node,web,miniapp,hid}` | `await using`, Web `ReadableStream`, 6-OS N-API v8 prebuilds, Browser WASM, and mini-program BLE |
| **Dart / Flutter** | [`dart/`](dart/) | pub.dev: `allblue`, `allblue_*`, `allblue_hid` | `Stream<Uint8List>` + `Future` (`dart:ffi` Native Assets & Flutter Web) |
| **Python** | [`python/`](python/) | PyPI: `allblue`, `allblue-hid` | Sync `with` + `asyncio` (`open_async`), ABI3 prebuilt wheels |
| **C# / .NET** | [`dotnet/`](dotnet/) | NuGet: `ALLBlue`, `ALLBlue.Hid` | `.NET 8+` NativeAOT `LibraryImport`, `IAsyncDisposable`, `IAsyncEnumerable` |
| **Go** | [`go/`](go/) | `github.com/fewensa/allblue/go` | Standard `io.ReadWriteCloser` + `context.Context` + `SetDeadline` |
| **Swift** | [`swift/`](swift/) | SwiftPM: `https://github.com/fewensa/allblue-swift.git` | Swift 6 `Sendable` `async/await` + `AsyncThrowingStream` (iOS 14+ / macOS 12+ / Linux) |
| **C / C++** | [`c/`](c/) | CMake / `pkg-config` / GitHub Release archives | ISO C11 `allblue.h` + header-only C++17 RAII `allblue.hpp` (exceptions & `*_nothrow`) |
| **Java / Kotlin** | [`jvm/`](jvm/) | GitHub Packages Maven & JitPack (`io.allblue:allblue-*`) | Zero-dep Java 11 `AutoCloseable` + Kotlin `Flow` |
| **Zig** | [`zig/`](zig/) | `build.zig.zon` (Zig `0.14+`) | Zig error unions, `reader()` / `writer()`, explicit allocators |

### Publishable Rust Workspace Crates (`rust/crates/`)

| Crate | Role | Crate | Role |
| :--- | :--- | :--- | :--- |
| [`allblue`](rust/crates/allblue) | Umbrella safe Rust SDK (`Channel`, `AsyncChannel`, `StdIoChannel`) | [`allblue-pal`](rust/crates/allblue-pal) | Auditable OS handles, `WakePipe`, `Win32OverlappedStream`, ObjC & JNI |
| [`allblue-core`](rust/crates/allblue-core) | OS-free Broadcast-Tee channel, `RingBuffer`, `FlowGate` & traits | [`allblue-ffi`](rust/crates/allblue-ffi) | C11 shared/static library (`liballblue` / `allblue.h`) |
| [`allblue-ble`](rust/crates/allblue-ble) | BLE GATT Central, profile resolver & `MacExtractor` | [`allblue-wasm`](rust/crates/allblue-wasm) | Lightweight `wasm32` Broadcast-Tee & write-slice planner |
| [`allblue-classic`](rust/crates/allblue-classic) | Bluetooth Classic RFCOMM SPP & Apple MFi `EASession` | [`allblue-hid`](rust/crates/allblue-hid) | Standalone `#![forbid(unsafe_code)]` discrete HID report SDK |
| [`allblue-usb`](rust/crates/allblue-usb) | Driverless Windows `UsbPrint`/`WinUSB`/`libusb`, Unix & OTG FD | [`allblue-hid-ffi`](rust/crates/allblue-hid-ffi) | Standalone C11 HID library (`liballblue_hid` / `allblue_hid.h`) |
| [`allblue-serial`](rust/crates/allblue-serial) | Win32 `COM`, POSIX `termios` & Android rootless USB-UART | | |

---

## Quick-Start Examples

### Rust (`allblue`)

```rust
use std::time::Duration;
use allblue::{ALLBlue, WriteMode, usb::UsbEndpoint};

let ch = ALLBlue::open(UsbEndpoint::default_for(0x0FE6, 0x811E))?;
ch.clear_read_buffer()?;
ch.write(&[0x10, 0x04, 0x01], WriteMode::Default)?;
let mut ack = [0u8; 4];
ch.read_exact(&mut ack, Duration::from_secs(2))?;
ch.close()?;
```

### TypeScript / JavaScript (`allbluex`)

WeChat Mini-Program, UniApp, and Taro apps can import `allbluex/miniapp` for BLE discovery and byte streams. [Mini-program guide](ts/packages/miniapp/README.md)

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

### C# / .NET (`ALLBlue`) & Go (`github.com/fewensa/allblue/go`)

```csharp
using Blue = AllBlue.ALLBlue;
using AllBlue.Endpoints;

await using var ch = await Blue.OpenAsync(new SerialEndpoint("/dev/ttyUSB0"));
await ch.WriteAsync(new byte[] { 0x41, 0x54, 0x0D });
var reply = await ch.ReadExactAsync(4, TimeSpan.FromSeconds(2));
```

```go
ch, err := allblue.Open(ctx, serial.Endpoint{Path: "/dev/ttyUSB0", BaudRate: 115200})
if err != nil {
    return err
}
defer ch.Close()
_, err = ch.Write(payload)
```

### Swift (`ALLBlue`) & C++17 (`c/`)

```swift
import ALLBlue
import Foundation

let ch = try await ALLBlue.open(.serial(path: "/dev/ttyUSB0"))
defer { ch.close() }
try await ch.write(Data([0x41, 0x54, 0x0D]))
let reply = try await ch.readExact(length: 4, timeout: 2)
```

```cpp
#include <allblue/allblue.hpp>

auto ch = allblue::ALLBlue::open(allblue::UsbEndpoint(0x0FE6, 0x811E));
ch.write(payload.data(), payload.size(), allblue::WriteMode::Default);
auto reply = ch.read_exact(4, std::chrono::seconds(2));
```

---

## Native Binary Resolution & Local Builds

Non-Rust SDKs resolve `liballblue` and `liballblue_hid` through a 4-step lock-protected pipeline (`ALLBLUE_LIB_DIR` -> `ALLBLUE_BUILD_FROM_SOURCE=1` -> verified `ALLBLUE_CACHE_DIR` -> flock-serialized SHA-256 verified release download):

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Loads prebuilt `liballblue.{so,dylib}` / `allblue.dll` directly from an explicit directory (highest priority). |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Disables downloads and builds `allblue-ffi` / `allblue-hid-ffi` locally via Cargo (`--profile release-ffi`). |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download` for internal mirrors or air-gapped caches. |
| `ALLBLUE_OFFLINE=1` | Forbids network access; requires `ALLBLUE_LIB_DIR`, source build, or a verified warm cache hit. |
| `ALLBLUE_CACHE_DIR` | Overrides the local SHA-256 verified binary cache root (`~/.cache/allblue` by default). |

Common workspace verification recipes (`Justfile`):

```sh
just check-hygiene        # Enforce Safe/Unsafe boundaries, zero-Tokio graph, and declarative entrypoints
just test-rust            # Run workspace unit and loopback integration suites
just gen-headers-verify   # Verify C11 & C++17 -Wpedantic -Werror header parity
just build-wasm           # Build and wasm-opt -Oz optimize allblue_wasm.wasm
```

## License

Released under the [MIT License](LICENSE).
