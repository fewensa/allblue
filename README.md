![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](docs/assets/allblue-banner.jpg)

# ALLBlue

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](rust/Cargo.toml)
[![Transports](https://img.shields.io/badge/Transports-BLE%20%7C%20Classic%20%7C%20USB%20%7C%20Serial%20%7C%20Net%20%7C%20HID-0a7ea4)](#platform--capability-support)
[![SDKs](https://img.shields.io/badge/11%20Peer%20SDKs-Rust%20%7C%20C%2B%2B%20%7C%20Dart%20%7C%20Go%20%7C%20Python%20%7C%20TS%20%7C%20JVM%20%7C%20Zig%20%7C%20.NET%20%7C%20Swift%20%7C%20ArkTS-4b5563)](#eleven-peer-language-sdks)

---

## Marine Codenames

**ALLBlue** connects five transports behind one two-stage contract — protocol-typed endpoint addressing on `open(endpoint)`, followed by a single bidirectional `ALLBlueChannel`:

| Marine Codename | Hardware Bus | Physical Nature | Modular Packages |
| :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | Agile low-energy radio bursts, dynamic `ATT_MTU - 3` slicing & `IvtFf03` credit flow | `allblue-ble` · `allblue_ble` · `@allbluex/web` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | Sustained BR/EDR cruiser over RFCOMM sockets & Apple MFi `ExternalAccessory` | `allblue-classic` · `allblue_classic` |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | Suction-pad plug-and-attach — driverless Windows `usbprint.sys` / `WinUSB` & WebUSB | `allblue-usb` · `allblue_usb` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | Sinuous copper line firing 8-bit clean TX/RX pulses (`termios` / Win32 `COM` / Web Serial) | `allblue-serial` · `allblue_serial` |
| **Dolphin** | **Net** | Raw TCP/UDP and parameterized UDP/mDNS discovery over Ethernet or Wi-Fi | `allblue-net` · `allblue_net` · `@allbluex/net` |
| **Anglerfish** *(Companion)* | **HID** *(Discrete Reports)* | Framed `[report_id + payload]` packets in an isolated sibling library (`allblue-hid`) | `allblue-hid` · `allblue_hid` · `@allbluex/hid` · `ALLBlue.Hid` |

---

## Platform & Capability Support

| Capability | Android | iOS | HarmonyOS | macOS | Windows | Linux | Web | MiniApp |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ | ✅ | — | — |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | — | ✅ | — | — | — | — |
| **USB** *(Bulk / Vendor / Printer / WebUSB)* | ✅ | — | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Serial** *(UART / USB-Serial / Web Serial)* | ✅ | — | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | — | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | — | ✅ | ✅ | ✅ | — | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | — | ✅ | ✅ | ✅ | — | ✅ |
| **HID** *(Standalone `allblue-hid` / WebHID)* | ✅ | — | ✅ | ✅ | ✅ | ✅ | ✅ | — |

HarmonyOS NEXT (OpenHarmony API 12+) supports BLE, Classic SPP, USB Host, Serial (USB-Serial bridges on API 12+ and native `serialManager` on API 19+), Net (TCP/UDP, UDP/mDNS discovery, and process/socket network binding via `OH_NetConn_BindSocket`), and HID (control transfer fallback on API 12+ and interrupt transfers on API 16+); public Wi-Fi hotspot join/scan APIs remain unsupported on HarmonyOS and return `Unsupported`. MiniApp network discovery supports UDP probes, TCP candidates, and DNS-SD when the host exposes service discovery. MiniApp Wi-Fi scans require an Android host. Browser hardware access depends on the APIs exposed by the browser. [MiniApp host capabilities](ts/packages/miniapp/README.md#browse-dns-sd-services-on-the-host)

| Caller operation | Platform or transport behavior |
| --- | --- |
| Reopen a discovered device | Pass the selected record to the SDK’s endpoint conversion. CoreBluetooth supplies a peripheral UUID, WinRT BLE supplies an address, and BlueZ uses its reported address or object path. Android USB grants belong to one attachment. Windows USB uses the exact PnP instance or interface ID returned by its backend. Rediscover after a detach or driver change. [Windows USB selection](rust/crates/allblue-usb/README.md#selecting-a-discovered-windows-device) |
| Open a network endpoint | TCP is a byte stream. UDP packet watchers preserve datagram boundaries and the sender. Native discovery identifies candidates by protocol, host and port. On iOS, declare LAN usage and the Bonjour service types the host browses. Some multicast and broadcast operations also require Apple’s signed multicast entitlement. [Network endpoints](rust/crates/allblue-net/README.md) · [Apple host configuration](docs/APPLE_PLATFORM_REQUIREMENTS.md) |
| Receive continuously | On a native TCP or Classic stream with blocking overflow, a watch-only caller can keep receiving beyond the pull-buffer capacity. The pull buffer retains a bounded tail. Starting pull reads activates independent backpressure. Clearing that buffer leaves watcher queues intact. The Dart Socket path has its own queue and overflow contract. [Watcher delivery](docs/ABI_AND_API_STABILITY.md#watcher-delivery) · [Dart Socket](dart/packages/allblue_net/README.md#ownership-and-io-contract) |
| Observe a write | The report identifies the confirmed prefix, bytes with uncertain delivery, and the known unsent suffix. Native TCP and UDP confirm OS acceptance. A peer application can confirm processing with a protocol reply. Caller cancellation uses status `-11`. [Write completion and cancellation](docs/ABI_AND_API_STABILITY.md#write-completion-and-cancellation) |

---

## Architecture & Core Guarantees

**ALLBlue** replaces fragmented per-OS hardware stacks with a runtime-free (zero-Tokio), `#![forbid(unsafe_code)]` Rust core exposed over an ISO C11 ABI ([`c/include/allblue/allblue.h`](c/include/allblue/allblue.h), [`c/include/allblue/allblue_hid.h`](c/include/allblue/allblue_hid.h), [`c/include/allblue/allblue_ohos.h`](c/include/allblue/allblue_ohos.h)) and a lightweight WebAssembly state machine ([`rust/crates/allblue-wasm`](rust/crates/allblue-wasm)):

```mermaid
flowchart TD
    SDK["11 Peer Top-Level Language SDKs<br/>rust/ · c/ · dart/ · go/ · python/ · ts/ · jvm/ · zig/ · dotnet/ · swift/ · arkts/"]
    FFI["allblue-ffi (C11 ABI v1)"]
    HIDFFI["allblue-hid-ffi (C11 ABI v1)"]
    BLE["allblue-ble<br/>(Flying Fish · BLE)"]
    CLS["allblue-classic<br/>(Sharktooth · SPP/MFi)"]
    USB["allblue-usb<br/>(Remora · Bulk/UsbPrint)"]
    SER["allblue-serial<br/>(Electric Eel · UART)"]
    NET["allblue-net (Dolphin)<br/>Raw TCP/UDP, UDP/mDNS discovery and Wi-Fi hotspot"]
    HID["allblue-hid (#![forbid(unsafe_code)])<br/>(Anglerfish · Output / Input / Feature)"]
    CORE["allblue-core (#![forbid(unsafe_code)])<br/>Zero-Tokio Broadcast-Tee Engine & Pluggable Flow Control"]
    PAL["allblue-pal · OS-Native Drivers<br/>WinRT · Winsock · UsbPrint/WinUSB · CoreBluetooth · MFi EA · BlueZ · usbfs · termios · JNI · OHOS Host"]

    SDK --> DART["allblue_net (Dart)"] --> FFI
    SDK --> NODE["@allbluex/net (Node.js)"] --> FFI
    SDK --> MINI["@allbluex/miniapp · WeChat / UniApp / Taro<br/>BLE + raw TCP/UDP + Wi-Fi hotspot"] --> HOST["Mini-program host APIs"]
    SDK --> WEB["Browser runtimes"] --> WASM["allblue-wasm + Web Bluetooth / WebUSB / Web Serial"]
    SDK --> FFI
    SDK --> HIDFFI
    FFI --> BLE & CLS & USB & SER & NET
    HIDFFI --> HID
    BLE & CLS & USB & SER & NET --> CORE
    BLE & CLS & USB & SER & NET --> PAL
    HID --> PAL
```

### Broadcast-Tee Dual-Track Channel (`ALLBlueChannel`)

Open a typed endpoint to get a channel. Each inbound chunk goes to the pull buffer and to active byte watchers. Packet watchers preserve transport boundaries, such as a UDP datagram or a BLE notification. TCP applications supply their own message framing.

```mermaid
flowchart LR
    HW["Hardware Endpoint<br/>BLE · Classic · USB · Serial · Net"]
    TEE(("Broadcast<br/>Tee"))
    TA["Track A · Push Wire-Taps<br/>watch() for bytes · watch_packets() for packet boundaries"]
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

| Transport | Windows | macOS | Linux | iOS | Android | HarmonyOS | Browser (Web) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | WinRT | CoreBluetooth | BlueZ D-Bus | CoreBluetooth | BluetoothGatt | Connectivity Kit BLE | Web Bluetooth |
| **Bluetooth Classic** *(SPP / MFi)* | Winsock RFCOMM | IOBluetooth / EA | BlueZ RFCOMM | ExternalAccessory (MFi) | BluetoothSocket | Connectivity Kit SPP | — |
| **USB** *(Bulk / Vendor / Printer)* | UsbPrint + WinUSB + libusb | IOKit + libusb | usbfs + libusb | — | USB Host (OTG FD) | `usbManager` | WebUSB |
| **Serial** *(UART / CDC-ACM)* | Win32 Overlapped COM | POSIX termios | POSIX termios | — | USB-Serial OTG | USB-Serial + `serialManager` | Web Serial |
| **Net** *(TCP / UDP)* | Winsock | BSD sockets | Linux sockets | BSD sockets | Android sockets | OHOS sockets + `OH_NetConn_BindSocket` | — |
| **HID** *(Standalone `allblue-hid`)* | Win32 HidD + BT | IOHIDManager | hidraw / uhid | — | USB HID | `usbManager` HID | WebHID |

---

## Eleven Peer Language SDKs

Every ecosystem lives at the repository root as a first-class citizen:

| Language | Directory | Package Coordinates | Idiomatic Surface |
| :--- | :--- | :--- | :--- |
| **Rust** | [`rust/`](rust/) | crates.io: `allblue`, `allblue-*`, `allblue-hid` | `#![forbid(unsafe_code)]` `Channel`, `StdIoChannel`, optional `futures-core` `AsyncChannel` |
| **TypeScript / JS** | [`ts/`](ts/) | npm: `allbluex`, `@allbluex/{core,node,web,miniapp,net,hid}` | `await using`, Web `ReadableStream`, 6-OS N-API v8 prebuilds, Browser WASM, and mini-program BLE, TCP/UDP and Wi-Fi hotspot access |
| **Dart / Flutter** | [`dart/`](dart/) | pub.dev: `allblue`, `allblue_*`, `allblue_hid` | `Stream<Uint8List>` + `Future` (`dart:ffi` Native Assets, HarmonyOS NEXT plugin, & Flutter Web) |
| **Python** | [`python/`](python/) | PyPI: `allblue`, `allblue-hid` | Sync `with` + `asyncio` (`open_async`), platform-specific wheels |
| **C# / .NET** | [`dotnet/`](dotnet/) | NuGet: `ALLBlue`, `ALLBlue.Hid` | `.NET 8+` NativeAOT `LibraryImport`, `IAsyncDisposable`, `IAsyncEnumerable` |
| **Go** | [`go/`](go/) | `github.com/fewensa/allblue/go` | Standard `io.ReadWriteCloser` + `context.Context` + `SetDeadline` |
| **Swift** | [`swift/`](swift/) | SwiftPM: `https://github.com/fewensa/allblue-release.git` | Swift 6 `Sendable` `async/await` + `AsyncThrowingStream` (iOS 14+ / macOS 12+ / Linux) |
| **C / C++** | [`c/`](c/) | CMake / `pkg-config` / GitHub Release archives | ISO C11 `allblue.h` + `allblue_ohos.h` + header-only C++17 RAII `allblue.hpp` (exceptions & `*_nothrow`) |
| **Java / Kotlin** | [`jvm/`](jvm/) | Public Maven mirror (`io.allblue:allblue-*`) | Zero-dep Java 11 `AutoCloseable` + Kotlin `Flow` |
| **Zig** | [`zig/`](zig/) | `build.zig.zon` (Zig `0.14+`) | Zig error unions, `reader()` / `writer()`, explicit allocators |
| **ArkTS (HarmonyOS)** | [`arkts/`](arkts/) | GitHub Release HAR: `allblue-v<ver>-ohos-arkts.har` | Strict ArkTS `Promise` + watcher callbacks backed by bundled `arm64-v8a` & `x86_64` N-API DSOs |

### Publishable Rust Workspace Crates (`rust/crates/`)

| Crate | Role | Crate | Role |
| :--- | :--- | :--- | :--- |
| [`allblue`](rust/crates/allblue) | Umbrella safe Rust SDK (`Channel`, `AsyncChannel`, `StdIoChannel`) | [`allblue-pal`](rust/crates/allblue-pal) | Auditable OS handles, `WakePipe`, `Win32OverlappedStream`, ObjC & JNI |
| [`allblue-core`](rust/crates/allblue-core) | OS-free Broadcast-Tee channel, `RingBuffer`, `FlowGate` & traits | [`allblue-ffi`](rust/crates/allblue-ffi) | C11 shared/static library (`liballblue` / `allblue.h`) |
| [`allblue-ble`](rust/crates/allblue-ble) | BLE GATT Central, profile resolver & `MacExtractor` | [`allblue-wasm`](rust/crates/allblue-wasm) | Lightweight `wasm32` Broadcast-Tee & write-slice planner |
| [`allblue-classic`](rust/crates/allblue-classic) | Bluetooth Classic RFCOMM SPP & Apple MFi `EASession` | [`allblue-hid`](rust/crates/allblue-hid) | Standalone `#![forbid(unsafe_code)]` discrete HID report SDK |
| [`allblue-usb`](rust/crates/allblue-usb) | Driverless Windows `UsbPrint`/`WinUSB`/`libusb`, Unix & OTG FD | [`allblue-hid-ffi`](rust/crates/allblue-hid-ffi) | Standalone C11 HID library (`liballblue_hid` / `allblue_hid.h`) |
| [`allblue-serial`](rust/crates/allblue-serial) | Win32 `COM`, POSIX `termios` & Android rootless USB-UART | [`allblue-net`](rust/crates/allblue-net) | TCP/UDP channels, LAN discovery and hotspot association |

---

See [Transport capabilities](docs/transport-capabilities.md) for native build profiles and synchronous SDK queries.

## Quick-Start Examples

### JVM (Java / Kotlin)

The [release mirror](https://github.com/fewensa/allblue-release) serves `io.allblue` artifacts without credentials, including versions as far back as `0.2.1`.
For Android HID, `io.allblue:allblue-hid-android:0.4.0` brings in the Java HID API and the native libraries.

```kotlin
// settings.gradle.kts
dependencyResolutionManagement {
    repositories {
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        maven {
            url = uri("https://raw.githubusercontent.com/fewensa/allblue-release/main/maven")
            content { includeGroup("io.allblue") }
        }
    }
}
```

```groovy
// settings.gradle
dependencyResolutionManagement {
    repositories {
        maven { url = uri('https://maven-central.storage-download.googleapis.com/maven2') }
        maven {
            url = uri('https://raw.githubusercontent.com/fewensa/allblue-release/main/maven')
            content { includeGroup 'io.allblue' }
        }
    }
}
```

```xml
<!-- pom.xml -->
<repositories>
  <repository>
    <id>allblue</id>
    <url>https://raw.githubusercontent.com/fewensa/allblue-release/main/maven</url>
  </repository>
</repositories>
```

After the `v0.2.0` release, choose one repository and its matching coordinates.
For GitHub Packages, use a GitHub username and a token with package read access.

```kotlin
// settings.gradle.kts
dependencyResolutionManagement {
    repositories {
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        maven {
            url = uri("https://maven.pkg.github.com/fewensa/allblue")
            credentials {
                username = providers.environmentVariable("GITHUB_ACTOR").orNull
                password = providers.environmentVariable("GITHUB_TOKEN").orNull
            }
        }
    }
}

// build.gradle.kts
dependencies { implementation("io.allblue:allblue-java:0.4.0") }
```

For the public JitPack build of the tag:

```kotlin
// settings.gradle.kts
dependencyResolutionManagement {
    repositories {
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        maven { url = uri("https://jitpack.io") }
    }
}

// build.gradle.kts
dependencies { implementation("com.github.fewensa.allblue:allblue-java:v0.4.0") }
```

The [JVM guide](jvm/README.md#installation-gradle--maven) includes the Kotlin, HID and Android artifacts.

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

WeChat Mini-Program, UniApp, and Taro apps can import `allbluex/miniapp` for BLE, raw TCP/UDP and Wi-Fi hotspot access. [Mini-program guide](ts/packages/miniapp/README.md)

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

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
