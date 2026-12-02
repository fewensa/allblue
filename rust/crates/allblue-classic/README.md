![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-classic

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)

> **ALLBlue Marine Codename — Sharktooth (Bluetooth Classic SPP & MFi)**: A sustained BR/EDR cruiser streaming full-duplex bytes over RFCOMM Serial Port Profile sockets and Apple MFi `ExternalAccessory` sessions.

`allblue-classic` provides the Bluetooth Classic transport backend for ALLBlue, bridging RFCOMM (`0x1101` and custom 128-bit service UUIDs) on Windows, Linux, macOS, and Android alongside Apple MFi `EASession` streams on iOS and macOS.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| `RFCOMM SPP` *(`SPP_STANDARD_UUID` `0x1101`)* | ✅ | — | ✅ | ✅ | ✅ |
| Custom 128-Bit `spp_uuid` Service Discovery | ✅ | — | ✅ | ✅ | ✅ |
| Explicit Secure / Insecure RFCOMM Toggle *(`secure`)* | ✅ | — | — | ✅ | ✅ |
| Apple MFi `ExternalAccessory` *(`EASession`)* | — | ✅ | ✅ | — | — |
| `devices` & Live `discover` *(`DeviceWatcher`)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| Broadcast-Tee `watch` + `read_exact` | ✅ | ✅ | ✅ | ✅ | ✅ |

---

## When to Depend on `allblue-classic` Directly

- **Depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue)** for applications using the unified `ALLBlue::open`, `ALLBlue::devices`, and `ALLBlue::discover` API across multiple buses.
- **Depend on `allblue-classic` directly** when targeting only Bluetooth Classic SPP / Apple MFi accessories or plugging a custom `ClassicBackend` into `ClassicChannelDriver::open`.

### Safety & Zero-Runtime Design

- `config.rs`, `discovery.rs`, and `driver.rs` enforce **`#![forbid(unsafe_code)]`**.
- Platform socket, Objective-C, and JNI backends enforce `unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- **Zero Tokio & Zero Cargo Feature Flags**: target-specific OS stacks compile automatically via `cfg` predicates with zero async runtime dependencies.

---

## Installation

```toml
[dependencies]
allblue-classic = "0.1"
```

---

## OS Backends (`allblue_classic::backend`)

| Target OS | `NativeBackend` Alias | Underlying Transport Stack |
| :--- | :--- | :--- |
| **Windows** | `WindowsRfcomm` | Winsock2 `WSASocketW(AF_BTH, SOCK_STREAM, BTHPROTO_RFCOMM)` with automatic kernel SDP channel lookup (`port = 0`, `serviceClassId = spp_uuid`) and `WSAEventSelect` + `CancelToken` waits |
| **Linux** | `LinuxBluez` | BlueZ 5 D-Bus `ProfileManager1` FD handoff and `AF_BLUETOOTH` / `BTPROTO_RFCOMM` non-blocking socket driven by `poll` + `WakePipe` |
| **macOS** | `AppleClassic` (`apple_ea` + `macos_iobt`) | Opens MFi `EAAccessoryManager` / `EASession` when `mfi_protocol` matches a connected MFi accessory; otherwise performs `IOBluetoothDevice` SDP lookup and opens `IOBluetoothRFCOMMChannel` for standard SPP peers |
| **iOS** | `AppleClassic` (`apple_ea`) | `EAAccessoryManager` + `EASession` (`inputStream` / `outputStream`) scheduled on a dedicated background `NSRunLoop` thread with `EAAccessoryDidDisconnectNotification` tracking *(requires `UISupportedExternalAccessoryProtocols` in `Info.plist`)* |
| **Android** | `AndroidClassic` | `io.allblue.android.ALLBlueClassicBridge`: calls `cancelDiscovery()` before connect, selects `createRfcommSocketToServiceRecord` (`secure = true`) or `createInsecureRfcommSocketToServiceRecord` (`secure = false`), and enforces connect timeouts via a watchdog |

---

## Stream Architecture

`ClassicChannelDriver::open` validates the endpoint deadline, establishes the OS `ClassicConnection`, and spawns a dedicated `classic-reader` thread that pushes `8 KiB` inbound frames directly into `allblue-core`'s Broadcast-Tee `InboundSink`:

```mermaid
flowchart LR
    EP["ClassicEndpoint<br/>device_id · spp_uuid<br/>mfi_protocol · secure"]
    BE["ClassicBackend::connect()<br/>RFCOMM Socket or MFi EASession"]
    RX["classic-reader Thread<br/>8 KiB blocking/interruptible read loop"]
    SINK["InboundSink (allblue-core)<br/>Track A WatchHub + Track B RingBuffer"]
    TX["ClassicChannelDriver::write_packet()<br/>64 KiB max_packet_size"]

    EP --> BE
    BE --> RX --> SINK
    TX --> BE
```

---

## Exported API Summary

- **Configuration**: `ClassicEndpoint::new(device_id)` (fields: `device_id`, `spp_uuid` defaulting to `SPP_STANDARD_UUID`, `mfi_protocol: Option<String>`, `secure: bool`, `connect_timeout: Duration`, `channel: ChannelConfig`), `SPP_STANDARD_UUID` (`00001101-0000-1000-8000-00805f9b34fb`), `Uuid`, `config::parse_address(&str) -> Result<[u8; 6]>`.
- **Driver & Traits**: `ClassicChannelDriver::open(&dyn ClassicBackend, ClassicEndpoint) -> Result<Channel>`, `ClassicBackend`, `ClassicConnection`, `backend::NativeBackend`, `backend::mock`.
- **Discovery**: `devices(&dyn ClassicBackend, Option<DeviceFilter>)`, `discover(&dyn ClassicBackend, Option<DeviceFilter>)`, `ClassicDevice`, `ClassicDetail` (`paired`, `rssi`, `spp_uuids`, `mfi_protocols`), `ClassicDeviceExt::to_endpoint`, `DeviceFilter`.

---

## Usage Examples

### Snapshot Discovery & Standard RFCOMM SPP (`0x1101`)

```rust
use allblue_classic::{
    devices, ClassicBackend, ClassicChannelDriver, ClassicDeviceExt, ClassicEndpoint,
};
use allblue_core::{DeviceDetail, Result, WriteMode};
use std::{sync::Arc, time::Duration};

fn stream_over_spp(backend: &dyn ClassicBackend) -> Result<()> {
    let paired = devices(
        backend,
        Some(Arc::new(|d| {
            matches!(&d.detail, DeviceDetail::Classic(c) if c.paired)
        })),
    )?;

    let ep = match paired.first() {
        Some(dev) => dev.to_endpoint()?,
        None => ClassicEndpoint::new("AA:BB:CC:11:22:33"),
    };

    let ch = ClassicChannelDriver::open(backend, ep)?;
    ch.clear_read_buffer();
    ch.write(b"\x1B\x40READY\r\n", WriteMode::Default)?;

    let mut reply = [0u8; 32];
    let _n = ch.read(&mut reply, Some(Duration::from_secs(3)))?;
    ch.close()
}
```

### Cross-Platform SPP + Apple MFi `ExternalAccessory` Endpoint

Populating both `spp_uuid` and `mfi_protocol` lets the same `ClassicEndpoint` connect over RFCOMM on Windows/Linux/Android/macOS and over MFi `EASession` on iOS:

```rust
use allblue_classic::{ClassicEndpoint, SPP_STANDARD_UUID};
use std::time::Duration;

fn cross_platform_classic_endpoint(device_id: &str) -> ClassicEndpoint {
    let mut ep = ClassicEndpoint::new(device_id);
    ep.spp_uuid = SPP_STANDARD_UUID;
    ep.mfi_protocol = Some("com.acme.datapath".into());
    ep.secure = true;
    ep.connect_timeout = Duration::from_secs(8);
    ep
}
```

### Unauthenticated RFCOMM with a Custom 128-Bit Service UUID

```rust
use allblue_classic::{ClassicEndpoint, Uuid};

fn insecure_vendor_endpoint(addr: &str) -> Result<ClassicEndpoint, uuid::Error> {
    let mut ep = ClassicEndpoint::new(addr);
    ep.spp_uuid = "94f39d29-7d6d-437d-973b-fba39e49d4ee".parse::<Uuid>()?;
    ep.secure = false;
    Ok(ep)
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
