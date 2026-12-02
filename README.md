# ALLBlue

**One unified byte-stream interface for BLE, Bluetooth Classic (SPP / MFi), USB, and Serial — across every OS, browser, and programming language.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Transports](https://img.shields.io/badge/Transports-BLE%20%7C%20Classic%20%7C%20USB%20%7C%20Serial-0A7EA4)](#supported-transports--platforms)
[![Languages](https://img.shields.io/badge/SDKs-Rust%20%7C%20C%2FC%2B%2B%20%7C%20Dart%20%7C%20Go%20%7C%20Python%20%7C%20TS%20%7C%20JVM%20%7C%20Zig%20%7C%20.NET%20%7C%20Swift-4B5563)](#ten-peer-language-sdks)

---

## Architecture Overview

Hardware I/O typically forces applications to maintain separate stacks per transport and operating system: GATT notifications for BLE, RFCOMM sockets or Apple MFi `ExternalAccessory` sessions for Classic Bluetooth, kernel pipes or `libusb` for USB, and `termios` or Win32 `COM` ports for Serial — then duplicate everything for Web Bluetooth, WebUSB, and Web Serial.

**ALLBlue** solves this with a layered, zero-Tokio Rust core exposed over a minimal C11 ABI (`allblue.h` / `allblue_hid.h`) and WebAssembly (`allblue-wasm`) to ten peer top-level language SDKs:

```text
+------------------------------------------------------------------------------+
|  10 Peer Top-Level Language SDKs                                             |
|  rust/  c/  dart/  go/  python/  ts/  jvm/  zig/  dotnet/  swift/            |
+--------------------------------------+---------------------------------------+
|  FFI & Web Boundaries                |  Standalone Report-Oriented HID       |
|  allblue-ffi (C11 ABI v1)            |  allblue-hid-ffi (C11 ABI v1)         |
|  allblue-wasm (wasm32 core)          |  allblue-hid (USB / BT / WebHID)      |
+--------------------------------------+---------------------------------------+
|  Modular Transport Crates (umbrella: allblue)                                |
|  allblue-ble   allblue-classic   allblue-usb   allblue-serial                |
+------------------------------------------------------------------------------+
|  allblue-core (#![forbid(unsafe_code)], zero-Tokio Broadcast-Tee engine)     |
+------------------------------------------------------------------------------+
|  allblue-pal (OS-native BLE, RFCOMM/MFi, USB, Serial, HID, & overlap I/O)    |
+------------------------------------------------------------------------------+
```

### Locked Core Contract

Every SDK implements the same two-stage contract without leaking transport internals into application code:

1. **Locked 3-Method `ALLBlue` Entrypoint**:
   - `open(endpoint)` — Opens a typed endpoint (`BleEndpoint`, `ClassicEndpoint`, `UsbEndpoint`, or `SerialEndpoint`) and returns a unified `ALLBlueChannel`.
   - `devices(transport, filter)` — Returns an immediate snapshot of matching `ALLBlueDevice` records (each providing `toEndpoint()`).
   - `discover(transport, filter)` — Streams live discovery and hotplug events; canceling the subscription immediately stops underlying radio scans.
2. **Unified 11-Member Broadcast-Tee `ALLBlueChannel`**:
   - **State & geometry**: `state`, `maxPacketSize`
   - **Write & flow control**: `write`, `setCustomFlow`
   - **Track B (command/response ring buffer)**: `read`, `readExact`, `tryRead`, `clearReadBuffer`
   - **Track A (independent push wire-taps)**: `watch`, `watchState`
   - **Lifecycle**: `close`
   - Inbound hardware frames are teed to Track A watchers and Track B readers simultaneously so watchers never steal bytes from pull reads, and `clearReadBuffer()` never drops watcher frames.
3. **Reserved Extension Discriminants (`Custom = 1000`)**:
   - `WriteMode`: `Default = 0`, `SinglePacket = 1`, `Chunked = 2`, `IvtFf03 = 3`, `4..999` reserved, `CustomFlow = 1000`.
   - `BleProfile`: `Auto = 0`, `IvtFf00 = 1`, `FscUart = 2`, `3..999` reserved, `Custom = 1000`.
4. **Standalone `ALLBlueHidDevice` (`allblue-hid`)**:
   - Packet/report devices live outside the byte-stream core with an independent API (`open`, `devices`, `discover`, `writeOutputReport`, `readInputReport`, `sendFeatureReport`, `getFeatureReport`, `watchInputReports`, `close`) that always passes report IDs separately from payload bytes (including report ID `0`).

### Key Engineering Properties

- **Zero-Tokio, Memory-Safe Core**: `allblue-core`, `allblue`, `allblue-hid`, and `allblue-hwsim` enforce `#![forbid(unsafe_code)]`; no async runtime is embedded in native libraries.
- **Pluggable Flow Control**: `Chunked` dynamic MTU slicing, `SinglePacket` passthrough, built-in `IvtFf03` credit/MTU negotiation (with automatic `Chunked` fallback when FF03 is absent), and synchronous `CustomFlow = 1000` user parsers backed by zero-spin condition variables.
- **Driverless Windows USB**: Automatic triple-backend probing (`usbprint.sys` direct `FILE_FLAG_OVERLAPPED` pipe -> native `WinUSB` -> `libusb`) without replacing inbox Windows drivers.
- **Native + Browser Parity**: Desktop and mobile native backends alongside Web Bluetooth, WebUSB, Web Serial, and WebHID.

---

## Supported Transports & Platforms

| Transport | Windows | macOS | Linux | iOS | Android | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ | CoreBluetooth | BluetoothGatt | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | IOBluetooth / EA | BlueZ RFCOMM | ExternalAccessory (MFi) | BluetoothSocket | — |
| **USB** *(Bulk / Vendor / Printer)* | UsbPrint + WinUSB + libusb | IOKit + libusb | usbfs + libusb | — | USB Host (OTG) | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 COM | POSIX termios | POSIX termios | — | USB-Serial OTG | Web Serial |
| **HID** *(Standalone `allblue-hid`)* | Win32 HidD + BT | IOHIDManager | hidraw / uhid | — | HidHost + USB | WebHID |

---

## Ten Peer Language SDKs

All ten SDKs live as peer top-level directories, implement the locked 3-method `ALLBlue` entrypoint, 11-member Broadcast-Tee `ALLBlueChannel`, `Custom = 1000` discriminants, and standalone `ALLBlueHidDevice` companion module:

| SDK | Directory | Idiomatic Channel & HID Surface | Distribution / Package |
| :--- | :--- | :--- | :--- |
| **Rust** | [`rust/`](rust/) | Safe `Channel`, `StdIoChannel`, optional `futures-core` `AsyncChannel`, `ALLBlueHidDevice` | crates.io (`allblue`, `allblue-*`, `allblue-hid`) |
| **C / C++** | [`c/`](c/) | Pure C11 `allblue.h` / `allblue_hid.h` + header-only C++17 RAII `allblue.hpp` / `allblue_hid.hpp` | CMake / `pkg-config` / Release archives |
| **Dart / Flutter** | [`dart/`](dart/) | `Stream<Uint8List>` + `Future` (`dart:ffi` Native Assets & Web), `allblue_hid` | pub.dev (`allblue`, `allblue_*`, `allblue_hid`) |
| **Go** | [`go/`](go/) | Standard `io.ReadWriteCloser` + `context.Context` + deadlines, `go/hid` | `github.com/fewensa/allblue/go` |
| **Python** | [`python/`](python/) | Sync `with` + `asyncio` (`open_async`) unified watchers, `allblue-hid` | PyPI (`allblue`, `allblue-hid`, platform wheels) |
| **TypeScript / JS** | [`ts/`](ts/) | `AsyncDisposable` (`await using`), Web streams, Node-API v8 + Browser Web, `@allbluex/hid` | npm (`allbluex`, `@allbluex/*`) |
| **Java / Kotlin** | [`jvm/`](jvm/) | Zero-dep Java 11 `AutoCloseable` (`.jar` / Android `.aar`) + Kotlin `Flow`, `allblue-hid` | Maven Central (`io.allblue:*`) |
| **Zig** | [`zig/`](zig/) | Zig 0.14 error unions, `reader()`/`writer()`, explicit allocators, `allblue_hid` module | `build.zig.zon` |
| **C# / .NET** | [`dotnet/`](dotnet/) | `.NET 8+` `LibraryImport`, `IAsyncDisposable`, `IAsyncEnumerable`, `ALLBlue.Hid` | NuGet (`ALLBlue`, `ALLBlue.Hid`) |
| **Swift** | [`swift/`](swift/) | Swift 6 `Sendable` `async/await` + `AsyncThrowingStream`, `ALLBlueHid` (iOS 14+ / macOS 12+ / Linux) | Swift Package Manager (XCFramework) |

---

## Quick-Start Examples

### Rust (`rust/`)

```rust
use std::time::Duration;
use allblue::{ALLBlue, Endpoint, WriteMode, usb::UsbEndpoint};

let ch = ALLBlue::open(Endpoint::Usb(UsbEndpoint::default_for(0x0FE6, 0x811E)))?;
ch.write(&payload, WriteMode::Default)?;
let mut ack = [0u8; 4];
ch.read_exact(&mut ack, Duration::from_secs(2))?;
for chunk in ch.watch() { // Also implements futures_core::Stream with the `async` feature
    println!("Push: {} B", chunk.len());
}
ch.close()?;
```

### C++17 (`c/`)

```cpp
#include <allblue/allblue.hpp>
using namespace allblue;
using namespace std::chrono_literals;

auto ch = ALLBlue::open(UsbEndpoint(0x0FE6, 0x811E));
auto watch = ch.watch([](const uint8_t*, size_t n) { /* Track A push callback */ });
ch.write(payload.data(), payload.size(), WriteMode::Default);
auto reply = ch.read(64, 2s);
```

### Dart / Flutter (`dart/`)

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

### Go (`go/`)

```go
ch, err := allblue.Open(ctx, usb.Endpoint{VID: 0x0FE6, PID: 0x811E})
if err != nil {
	return err
}
defer ch.Close()

if _, err := ch.Write(payload); err != nil {
	return err
}
err = ch.ReadExact(ackBuf)
```

### Python (`python/`)

```python
import allblue
from allblue import BleEndpoint, WriteMode

with allblue.open(BleEndpoint("AA:BB:CC:DD:EE:FF", write_mode=WriteMode.IVT_FF03)) as ch:
    ch.write(payload)
    ack = ch.read_exact(4, timeout=2.0)
    with ch.watch() as packets:  # Supports `async for` via await allblue.open_async(...)
        for chunk in packets:
            print("Push:", chunk.hex())
```

### TypeScript (`ts/`)

```ts
import { ALLBlue } from "allbluex";

await using ch = await ALLBlue.open({
  transport: "ble",
  deviceId: "AA:BB:CC:DD:EE:FF",
  writeMode: "chunked",
});
await ch.write(payload);
const ack = await ch.readExact(4, { timeoutMs: 2000 });
```

### Java (`jvm/`)

```java
import io.allblue.core.ALLBlueChannel;
import io.allblue.core.endpoint.SerialEndpoint;
import io.allblue.java.ALLBlue;
import java.time.Duration;

try (ALLBlueChannel ch = ALLBlue.open(SerialEndpoint.builder("/dev/ttyUSB0").build())) {
    ch.write(new byte[]{0x41, 0x54, 0x0D});
    byte[] reply = ch.readExact(4, Duration.ofSeconds(2));
}
```

### Zig (`zig/`)

```zig
const sdk = @import("allblue");

var ch = try sdk.open(.{ .serial = .{ .path = "/dev/ttyUSB0", .baud_rate = 115200 } });
defer ch.close();
try ch.writer().writeAll("status\n");
try ch.readExact(reply, 2000);
```

### C# / .NET (`dotnet/`)

```csharp
using Blue = AllBlue.ALLBlue;
using AllBlue.Endpoints;

await using var ch = await Blue.OpenAsync(new SerialEndpoint("/dev/ttyUSB0"));
await ch.WriteAsync(new byte[] { 0x41, 0x54, 0x0D });
var reply = await ch.ReadAsync(256, TimeSpan.FromSeconds(2));
```

### Swift (`swift/`)

```swift
import ALLBlue
import Foundation

let ch = try await ALLBlue.open(.serial(path: "/dev/ttyUSB0"))
defer { ch.close() }
try await ch.write(Data([0x41, 0x54, 0x0D]))
let reply = try await ch.readExact(length: 4, timeout: 2)
```

---

## Dual-Mode Binary Distribution & Native Resolver

Non-Rust SDKs resolve native `allblue` and `allblue-hid` libraries in a strict, deterministic order shared across all ecosystems (`scripts/allblue_resolver.py` is the reference implementation):

1. **Explicit Local Directory (`ALLBLUE_LIB_DIR`)**: Uses prebuilt release names (`liballblue.so`, `allblue.dll`, `liballblue.dylib`) or Cargo `_ffi` names (`liballblue_ffi.so`, etc.) directly without network access.
2. **Local Source Escape Hatch (`ALLBLUE_BUILD_FROM_SOURCE=1`)**: Disables release downloads and builds `allblue-ffi` / `allblue-hid-ffi` locally using Cargo's `release-ffi` profile (`CARGO_BUILD_JOBS=4`).
3. **Verified Platform Cache (`ALLBLUE_CACHE_DIR`)**: Reuses previously extracted libraries under `~/.cache/allblue/` (or platform cache) once validated against the atomic `.complete` marker.
4. **SHA-256-Pinned Release Archive Download**: Acquires a cross-process target lock, downloads the pinned archive from GitHub Releases (or `ALLBLUE_MIRROR_URL`), verifies its exact SHA-256 digest before extraction, inspects archive paths against traversal/symlink attacks, and atomically publishes the cache entry.

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Absolute path to a directory containing prebuilt or Cargo `release-ffi` native libraries (highest priority). |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds native libraries locally from a source checkout (`cargo fetch --manifest-path rust/Cargo.toml` enables fully offline builds). |
| `ALLBLUE_MIRROR_URL` | Overrides the default release download base URL for corporate proxies or internal artifact mirrors. |
| `ALLBLUE_OFFLINE=1` | Disables all network downloads and requires either `ALLBLUE_LIB_DIR`, `ALLBLUE_BUILD_FROM_SOURCE=1`, or a verified warm cache hit. |
| `ALLBLUE_CACHE_DIR` | Overrides the local verified binary cache directory. |

### Offline & Air-Gapped Builds

```sh
# 1. Pre-populate Cargo dependencies on a connected machine:
export CARGO_BUILD_JOBS=4
cargo fetch --manifest-path rust/Cargo.toml

# 2. Build completely offline from source:
ALLBLUE_BUILD_FROM_SOURCE=1 cargo build --manifest-path rust/Cargo.toml \
  --offline -p allblue-ffi -p allblue-hid-ffi --profile release-ffi

# Or point any SDK at a pre-staged verified cache without network access:
ALLBLUE_OFFLINE=1 ALLBLUE_CACHE_DIR=/opt/allblue-cache <sdk-command>
```

### Hash-Pin Sync & Binary Size Budgets

Release SHA-256 digests are synchronized across all 9 non-Rust SDK manifests (`c/`, `dart/`, `go/`, `python/`, `ts/`, `jvm/`, `zig/`, `dotnet/`, `swift/`) via `scripts/sync-sdk-hashes.py`, and release binaries are gated against strict RFC-0002 raw and compressed budgets:

- **Core shared library**: `<= 450 KiB` raw / `<= 220 KiB` gzip (`linux-full` 4-transport bundle uses `--profile linux-full`)
- **Slimmed static archive**: `<= 650 KiB` raw / `<= 250 KiB` gzip
- **Apple XCFramework**: `<= 3.2 MiB` raw / `<= 1.4 MiB` zip
- **Android AAR**: `<= 1.8 MiB` raw / `<= 900 KiB` gzip
- **WebAssembly (`allblue_wasm.wasm`)**: `<= 90 KiB` raw / `<= 40 KiB` gzip

Release operator hash-pin workflow before pushing a release tag (`vX.Y.Z`):

```sh
# 1. Trigger a dry-run release build on main to generate verified release-dist artifacts
gh workflow run release.yml --ref main -f dry_run=true

# 2. Download release-dist, verify manifest/checksums, and sync all 14 SDK hash-pin files
python3 scripts/prepare-release.py --run-id <run-id>
# (or: just prepare-release <run-id>)

# 3. Commit only the synced SDK hash-pin manifests to main
git add Package.swift c/ dart/ go/ python/ ts/ jvm/ zig/ dotnet/ swift/
git commit -m "chore(release): sync SDK SHA-256 pins for vX.Y.Z"

# 4. Push the pure SemVer release tag (auto-promotes verified dry-run artifacts;
#    or trigger explicitly with -f dry_run=false -f promote_run_id=<run-id>)
git tag vX.Y.Z && git push origin main vX.Y.Z
```

---

## Cloud vHIL & Local Verification Gates

ALLBlue validates every transport and all ten SDKs against real virtual kernel buses, OS drivers, and browser protocols in GitHub Actions (`.github/workflows/ci.yml`):

- **`vhil-linux`**: Isolated BlueZ + `btvirt` (BLE GATT profiles including `IvtFf00` with/without FF03 automatic fallback, `FscUart`, `CustomFlow = 1000`, and Classic SPP RFCOMM), pure-Rust USB/IP + `vhci-hcd` (Printer `0x07` IEEE-1284, Vendor `0xFF`, Android raw `usbfs` FD, FTDI/CP210x/CH340/CDC-ACM), `openpty` (`0x00..=0xFF`), and `/dev/uhid` (report ID `0x00` & `0x01..=0xFF`).
- **`vhil-windows`**: `FILE_FLAG_OVERLAPPED` 10 MiB duplex pipe stress, 1,000x 1 ms `CancelIoEx` DMA safety checks, and 32-bit `i686-pc-windows-msvc` struct-alignment verification.
- **`vhil-macos`**: `openpty` + `IOSSIOSPEED` serial transparency and headless Apple framework checks.
- **`vhil-web-android` & `rust-core-matrix`**: Playwright headless Chromium CDP `BluetoothEmulation` + W3C WebUSB/WebSerial/WebHID wire tests (`tests/web-vhil/`) and Android host JUnit tests (`platforms/android/`).
- **`vhil-polyglot`**: Live 10-language virtual hardware smoke suite across every SDK (`tests/vhil-polyglot/run-polyglot.sh`).

### Local Release-Gate Commands

Run all commands from the repository root with `export CARGO_BUILD_JOBS=4`:

```sh
export CARGO_BUILD_JOBS=4

# 1. Repository hygiene, clean-room, line-limit (< 600), and commit checks
python3 scripts/check-hygiene.py --check-commits origin/main..HEAD

# 2. C11 / C++17 ABI header verification (allblue.h & allblue_hid.h)
./scripts/gen-headers.sh --verify

# 3. SDK SHA-256 hash-pin drift check (against a generated release manifest)
python3 scripts/sync-sdk-hashes.py --manifest dist/manifest.json --check

# 4. Build core-only and full release-ffi artifacts & verify RFC-0002 size budgets
cargo build --manifest-path rust/Cargo.toml -p allblue-ffi --no-default-features \
  --profile release-ffi --target-dir rust/target-core-only
./scripts/slim-staticlib.sh --crate allblue \
  --input rust/target-core-only/release-ffi/liballblue_ffi.a \
  --output rust/target-core-only/release-ffi/liballblue.a
python3 scripts/check-size-budgets.py \
  --shared rust/target-core-only/release-ffi/liballblue_ffi.so \
  --static rust/target-core-only/release-ffi/liballblue.a

# 5. 5-scenario resolver fault-injection suite
#    (checksum mismatch, 16-process cold-cache lock contention,
#     ALLBLUE_OFFLINE=1 warm hit, ALLBLUE_MIRROR_URL override, ALLBLUE_BUILD_FROM_SOURCE=1)
python3 scripts/test-resolver-faults.py

# 6. Linux virtual kernel bus vHIL suite (set ALLBLUE_VHIL_REQUIRE_ALL=1 to require all buses)
./scripts/run-vhil-linux.sh

# 7. 10-language live virtual hardware polyglot smoke suite
./tests/vhil-polyglot/run-polyglot.sh
```

---

## Architecture & RFCs

Design specifications covering the zero-Tokio core, hardware transport backends, binary slimming pipeline, dual-mode resolver, cloud vHIL harness, and all ten SDKs are tracked in [GitHub Issues](https://github.com/fewensa/allblue/issues).

## License

Released under the [MIT License](LICENSE).
