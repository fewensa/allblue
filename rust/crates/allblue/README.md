![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)
[![Safe Rust](https://img.shields.io/badge/unsafe-forbid-2da44e.svg)](https://github.com/fewensa/allblue/blob/main/rust/crates/allblue/src/lib.rs)

> **ALLBlue Marine Codename — The Legendary Sea (Five Transports)**: Unifies Flying Fish (`ble`), Sharktooth (`classic`), Remora (`usb`), Electric Eel (`serial`), and Dolphin (`net`) behind a single `#![forbid(unsafe_code)]`, executor-agnostic Rust SDK.

`allblue` is the primary Rust crate for discovering and streaming bytes over Bluetooth Low Energy, Bluetooth Classic (SPP / Apple MFi), USB (Bulk / Vendor / IEEE-1284 Printer), Serial / UART, and TCP/UDP endpoints without pulling in an async runtime.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | — | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | — | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | ✅ | — | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion.

---

## When to Depend on `allblue` vs Sibling Crates

| Use Case | Recommended Crate |
| :--- | :--- |
| Application or library connecting to BLE, Classic, USB, Serial, or Net endpoints | **`allblue`** *(this crate — disable unused buses with `default-features = false`)* |
| Implementing a custom `RawDriver` or transport-agnostic protocol test harness without OS drivers | [`allblue-core`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-core) |
| Direct access to a single low-level OS backend trait (`BleBackend`, `UsbTransportBackend`, etc.) | [`allblue-ble`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-ble), [`allblue-classic`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-classic), [`allblue-usb`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-usb), [`allblue-serial`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-serial) |
| Discrete `[report_id + payload]` HID Input, Output, and Feature reports | [`allblue-hid`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-hid) *(standalone companion crate)* |

### Android app permissions from Rust or C

Package the ALLBlue Android host classes from `platforms/android`. In your
application's `onCreate`, call `ALLBlueAndroidHost.initialize(this)` and
`System.loadLibrary("allblue")`. When your activity becomes the foreground host,
call `ALLBlueAndroidHost.setCurrentActivity(this)`. Clear it with
`setCurrentActivity(null)` when that activity detaches. Flutter performs host
registration through its plugin.

Declare the permissions used by your transports in the application's manifest.
On Android 12 and later, BLE scan requires `BLUETOOTH_SCAN`, connecting requires
`BLUETOOTH_CONNECT`, and Classic discovery uses both. On Android 6–11,
declare legacy Bluetooth permissions and fine location for discovery.

From a worker thread, use `ALLBlue::access_status(AccessRequest::open(endpoint))`
or C's `allblue_access_status` for a silent check. On a user action, invoke
`request_access` or `allblue_request_access` on a worker thread. The registered
activity displays the system permission dialog. A ready result supplies the
endpoint for a subsequent noninteractive open. Activity detachment cancels its
pending requests.

### Safety & Runtime Guarantees

- **`#![forbid(unsafe_code)]`** at the crate root, with `clippy::unwrap_used = "deny"` and `clippy::expect_used = "deny"`.
- **Zero Tokio**: synchronous `Channel` uses OS readiness primitives and `Condvar` deadlines; optional `AsyncChannel` (`feature = "async"`) depends only on `futures-core`, `futures-io`, and `futures-channel`, running cleanly on `futures-lite`, `smol`, `tokio`, or custom executors.

---

## Installation & Cargo Features

```toml
[dependencies]
allblue = "0.2"

# Minimal USB + Serial build with executor-agnostic async:
# allblue = { version = "0.2", default-features = false, features = ["usb", "serial", "async"] }
```

| Feature | Default | Enables |
| :--- | :---: | :--- |
| `ble` | Yes | `allblue::ble` module (`BleEndpoint`, `BleProfile` / `BleGattProfile`, `CustomProfile`, `Uuid`, `WriteWithResponse`, `BleDriver`) |
| `classic` | Yes | `allblue::classic` module (`ClassicEndpoint`, `ClassicDriver`, `SPP_STANDARD_UUID`, `Uuid`) |
| `usb` | Yes | `allblue::usb` module (`UsbEndpoint`, `UsbBackend`, `UsbDriver`) |
| `net` | Yes | `allblue::net` TCP and UDP drivers, network discovery and Wi-Fi hotspot sessions (Dolphin). |
| `serial` | Yes | `allblue::serial` module (`SerialEndpoint`, `DataBits`, `Parity`, `StopBits`, `FlowControl`, `SerialDriver`) |
| `libusb` | No | Enables `usb` plus `allblue-usb/libusb` (`UsbBackend::Libusb` and 3rd-stage Windows `Auto` fallback) |
| `async` | No | `ALLBlue::open_async`, `Channel::into_async`, `AsyncChannel` (`futures_io::AsyncRead` + `AsyncWrite`), and `futures_core::Stream` on `Watcher`, `StateWatcher`, and `DeviceWatcher` |

---

## Crate Architecture

```mermaid
flowchart LR
    EP["Endpoint<br/>Ble · Classic · Usb · Serial · TCP / UDP · Custom"]
    OPEN["ALLBlue::open / open_with_config<br/>ALLBlue::open_async (feature = 'async')"]
    CH["Channel (ALLBlueChannel)<br/>Broadcast-Tee Handle"]
    STDIO["StdIoChannel<br/>std::io::Read + Write"]
    ASYNC["AsyncChannel<br/>futures_io::AsyncRead + AsyncWrite"]
    WATCH["Watcher / StateWatcher / DeviceWatcher<br/>Iterator + futures_core::Stream"]

    NET["allblue-net (Dolphin)"] --> EP
    EP --> OPEN --> CH
    CH --> STDIO
    CH --> ASYNC
    CH --> PACKETS["watch_packets · packet boundaries"]
    CH --> WATCH
```

---

## Public API Overview

### 1. Entrypoint (`ALLBlue` / alias `AllBlue`)

- `ALLBlue::open(endpoint: impl Into<Endpoint>) -> Result<Channel>`
- `ALLBlue::open_with_config(endpoint: impl Into<Endpoint>, cfg: ChannelConfig) -> Result<Channel>`
- `ALLBlue::open_async(endpoint: impl Into<Endpoint>) -> OpenFuture` *(requires `feature = "async"`)*
- `ALLBlue::devices(transport: Transport, filter: Option<&dyn Fn(&ALLBlueDevice) -> bool>) -> Result<Vec<ALLBlueDevice>>`
- `ALLBlue::discover(transport: Transport, filter: Option<DeviceFilter>) -> Result<DeviceWatcher>`

When `Transport::All` is passed to `devices` or `discover`, `allblue` queries every enabled transport feature and gracefully skips unavailable radios (such as powered-off Bluetooth adapters on headless hosts). Every returned `ALLBlueDevice` converts directly into a connectable `Endpoint` via `use allblue::ALLBlueDeviceExt;` (`device.to_endpoint()?`).

### 2. Channel (`Channel` / alias `ALLBlueChannel`)

| Method | Track / Role | Description |
| :--- | :--- | :--- |
| `state(&self) -> ConnectionState` | State | Current atomic state (`Connecting`, `Connected`, `Disconnecting`, `Disconnected`) |
| `max_packet_size(&self) -> usize` | Outbound | Negotiated per-packet payload limit (e.g. `ATT_MTU - 3` on BLE) |
| `write(&self, data: &[u8], mode: WriteMode) -> Result<()>` | Outbound | Thread-safe serialized write with `Default`, `SinglePacket`, `Chunked`, `IvtFf03`, or `CustomFlow` |
| `read(&self, buf: &mut [u8], timeout: Option<Duration>) -> Result<usize>` | Track B (Pull) | Reads available bytes from the `RingBuffer`, waiting up to `timeout` (`None` waits indefinitely) |
| `read_exact(&self, buf: &mut [u8], timeout: Duration) -> Result<()>` | Track B (Pull) | Fills `buf` completely before `timeout` (supports reads larger than `ring_capacity`) |
| `try_read(&self, buf: &mut [u8]) -> Result<usize>` | Track B (Pull) | Non-blocking drain; returns `Ok(0)` when open and empty |
| `clear_read_buffer(&self) -> Result<()>` | Track B (Pull) | Atomically discards unread Track B bytes without disturbing any Track A `Watcher` |
| `watch(&self) -> Watcher` | Track A (Push) | Independent push subscription (`Iterator<Item = Vec<u8>>` + `Stream`); auto-unregisters on `Drop` |
| `watch_state(&self) -> StateWatcher` | Track A (Push) | Streams `ConnectionState` transitions including terminal `Disconnected` |
| `set_custom_flow(&self, flow: impl Into<Option<CustomFlowConfig>>) -> Result<()>` | Flow Control | Installs, replaces, or clears (`None`) the `WriteMode::CustomFlow` controller |
| `write_report(bytes, mode, on_submitted)` | Write | Reports the confirmed prefix, bytes with uncertain delivery, and known unsent suffix. TCP and UDP confirm OS acceptance. A driver that observes full submission calls the optional callback once before returning the final report. |
| `cancel_writes()` | Write | Cancels writes active or queued on this channel at the cutoff. Subsequent writes use a new cancellation token. |
| `disconnect_reason(&self) -> Option<DisconnectReason>` | Lifecycle | Available by the first disconnected event. Its stable `kind` and optional driver diagnostic survive later close calls. |
| `close(&self) -> Result<()>` | Lifecycle | Idempotently closes the underlying driver and wakes all blocked readers/watchers |
| `stdio(&self)` / `stdio_builder(&self)` | Rust I/O | Wraps Track B + `write` in `StdIoChannel` (`std::io::Read` + `std::io::Write`) |
| `driver_as<T: 'static>(&self) -> Option<&T>` | Downcast | Borrows the concrete transport driver (e.g. `SerialDriver` for `set_dtr`/`set_rts`, `BleDriver` for `read_rssi`) |

---

## Externally managed connections

Implement `CustomDriver` on your byte driver. Open it with `ALLBlue::open(CustomEndpoint::new(driver.clone()))`.
Use the supplied `InboundSink` for received bytes, complete datagrams, or a witnessed terminal event. Remove that attachment's sink in `detach`. A borrowed close leaves the external connection available. Set `with_ownership(DriverOwnership::Transferred)` to close it on detach, including a failed attach. Ownership starts when attach is attempted.

## Transport Capabilities

The default includes all concrete transport features. Disable default features and select `bluetooth` (BLE and Classic), `wireless` (Bluetooth and network), or `mobile` (Bluetooth, network, and USB) for a smaller build.

```rust
use allblue::{supported_transports, supports_transport, Transport};

let available = supported_transports();
let show_usb = supports_transport(Transport::Usb);
```

## Usage Examples

### Snapshot Discovery, `to_endpoint()`, and Broadcast-Tee

```rust
use allblue::{ALLBlue, ALLBlueDeviceExt, DeviceDetail, Result, Transport, WriteMode};
use std::time::Duration;

fn query_usb_device() -> Result<()> {
    let devices = ALLBlue::devices(
        Transport::Usb,
        Some(&|d| matches!(&d.detail, DeviceDetail::Usb(u) if u.vid == 0x0FE6)),
    )?;
    let Some(dev) = devices.first() else {
        return Ok(());
    };

    let ch = ALLBlue::open(dev.to_endpoint()?)?;

    // Track A: background push wire-tap receives every inbound chunk independently
    let mut tap = ch.watch();
    std::thread::spawn(move || {
        for chunk in &mut tap {
            let _ = chunk.len();
        }
    });

    // Track B: clear stale bytes, send command, and read exact 4-byte response
    ch.clear_read_buffer()?;
    ch.write(&[0x10, 0x04, 0x01], WriteMode::Default)?;
    let mut status = [0u8; 4];
    ch.read_exact(&mut status, Duration::from_secs(2))?;
    ch.close()
}
```

### Serial `BufReader` (`StdIoChannel`) and Hardware Control Lines

```rust
use allblue::{
    serial::{FlowControl, SerialDriver, SerialEndpoint},
    ALLBlue, Result,
};
use std::{
    io::{BufRead, BufReader, Write},
    time::Duration,
};

fn read_serial_line(path: &str) -> Result<String> {
    let mut ep = SerialEndpoint::new(path, 115_200);
    ep.flow_control = FlowControl::RtsCts;

    let ch = ALLBlue::open(ep)?;
    if let Some(uart) = ch.driver_as::<SerialDriver>() {
        uart.set_dtr(true)?;
        uart.set_rts(true)?;
    }

    let mut io = ch
        .stdio_builder()
        .read_timeout(Some(Duration::from_secs(3)))
        .build();
    io.write_all(b"STATUS\r\n").ok();

    let mut line = String::new();
    let _ = BufReader::new(io).read_line(&mut line);
    Ok(line)
}
```

### Executor-Agnostic Async BLE with `IvtFf03` Flow Control (`feature = "async"`)

```rust
#[cfg(feature = "async")]
async fn ble_ivt_status(device_id: &str) -> allblue::Result<()> {
    use allblue::{
        ble::{BleEndpoint, BleGattProfile},
        ALLBlue, WriteMode,
    };
    use std::time::Duration;

    let mut ep = BleEndpoint::new(device_id);
    ep.profile = BleGattProfile::IvtFf00;
    ep.channel.write_stall_timeout = Some(Duration::from_secs(3));

    let ch = ALLBlue::open_async(ep).await?;
    let mut watcher = ch.watch();

    ch.write(b"STATUS\n", WriteMode::IvtFf03).await?;
    let mut ack = [0u8; 1];
    ch.read_exact(&mut ack, Duration::from_secs(3)).await?;

    if let Some(pkt) = futures_lite::StreamExt::next(&mut watcher).await {
        assert!(!pkt.is_empty());
    }
    ch.close().await
}
```

### Custom Credit & Dynamic MTU Protocol (`WriteMode::CustomFlow`)

```rust
use allblue::{CustomFlowConfig, FlowController, FlowDecision, Result, WriteMode};
use std::sync::Arc;

struct VendorFlow;

impl FlowController for VendorFlow {
    fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision {
        match packet {
            [0xAA, credits, hi, lo, ..] => {
                let mtu = u16::from_be_bytes([*hi, *lo]) as usize;
                FlowDecision {
                    credit_delta: i32::from(*credits),
                    new_mtu: (mtu >= 20).then_some(mtu),
                }
            }
            _ => FlowDecision::default(),
        }
    }
}

fn send_with_vendor_flow(ch: &allblue::Channel, payload: &[u8]) -> Result<()> {
    ch.set_custom_flow(CustomFlowConfig {
        initial_credits: 4,
        initial_mtu: Some(180),
        controller: Arc::new(VendorFlow),
    })?;
    ch.write(payload, WriteMode::CustomFlow)
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Discovery activity

```rust,no_run
use allblue::{ALLBlue, Transport};

let mut state = ALLBlue::watch_discovery_state(Transport::Serial)?;
let current = state.next();
let results = ALLBlue::discover(Transport::Serial, None)?;
assert!(ALLBlue::is_discovering(Transport::Serial)?);
results.stop();
state.close();
# Ok::<(), allblue::Error>(())
```

The watcher delivers its current Boolean first. Compatible simultaneous scans
share one backend until their last result subscription stops. Observing activity
and reading device snapshots do not start discovery. `Transport::All` observes
activity across the enabled selectors, including configured network probes.


A caller-managed GATT connection can implement `RawBleCapability` and return
`Some(self)` from `RawDriver::ble_capability`. Open the same borrowed
`CustomEndpoint`, then use `channel.ble()` for characteristic reads, resolved
profile, MTU and observable changes. This also works in builds without a
native BLE backend. The [vendor adapter test](tests/external_gatt.rs) uses
only the public Rust SDK.

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
