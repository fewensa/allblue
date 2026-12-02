![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-core

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)
[![Safe Rust](https://img.shields.io/badge/unsafe-forbid-2da44e.svg)](https://github.com/fewensa/allblue/blob/main/rust/crates/allblue-core/src/lib.rs)

> **ALLBlue Marine Codename — Ocean Core**: The `#![forbid(unsafe_code)]`, OS-independent deep-water engine powering ALLBlue's Broadcast-Tee channel, dynamic MTU chunker, and credit-based flow control.

`allblue-core` defines the transport traits (`RawDriver`, `InboundSink`, `DiscoveryBackend`, `DiscoverySink`), the dual-track `Channel` state machine, bounded `RingBuffer`, `WatchHub`, and `FlowGate` shared by every native ALLBlue transport and language binding.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi ExternalAccessory)* | — | ✅ | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | — | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | — | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ |

The matrix shows the transports available through compatible drivers using these shared contracts. Install the driver for the target platform.

---

## When to Depend on `allblue-core` Directly

- **Depend on `allblue-core`** when implementing a custom `RawDriver` or `DiscoveryBackend` (such as a simulated peripheral, TCP-bridged UART, or proprietary bus), or when sharing `ALLBlueDevice`, `WriteMode`, and `Error` types in transport-agnostic crates without linking any OS Bluetooth/USB/Serial libraries.
- **Depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue)** when opening real BLE, Bluetooth Classic, USB, or Serial hardware.

### Safety & Zero-Dependency Footprint

- **`#![forbid(unsafe_code)]`**, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- **Zero external dependencies by default**: default builds depend exclusively on the Rust standard library (`std`).
- **Zero Tokio**: optional `async` support adds only `futures-core` (`default-features = false`) and `atomic-waker`.

---

## Installation & Cargo Features

```toml
[dependencies]
allblue-core = "0.2"

# Optional executor-agnostic AsyncChannel and futures_core::Stream support:
# allblue-core = { version = "0.2", features = ["async"] }
```

| Feature | Default | Dependencies Added | Unlocks |
| :--- | :---: | :--- | :--- |
| *(none)* | Yes | *None (`std` only)* | `Channel`, `RingBuffer`, `WatchHub`, `FlowGate`, `Watcher` (`Iterator`), `RawDriver` |
| `async` | No | `futures-core`, `atomic-waker` | `AsyncChannel` + `futures_core::Stream` on `Watcher`, `StateWatcher`, and `DeviceWatcher` |

---

## Internal Architecture & Lock Discipline

Inbound frames pushed via `InboundSink::push_data` fan out across two decoupled tracks, while outbound writes pass through a thread-reentrant `WriteGate`, credit/readiness `FlowGate`, and per-permit dynamic `next_chunk` slicer:

```mermaid
flowchart TD
    DRV["RawDriver + InboundSink<br/>(Transport Implementation)"]
    HUB["WatchHub (Track A)<br/>Snapshot-and-release callback dispatch<br/>Zero allocation when active_watchers == 0"]
    RING["RingBuffer (Track B)<br/>Default 64 KiB · DropOldest / Block / DropNewest<br/>Single-deadline Condvar waits"]
    GATE["WriteGate -> FlowGate -> WritePermit<br/>Reserves OS readiness & IvtFf03 / CustomFlow credit<br/>Auto-refunds credit if dropped uncommitted"]
    CHUNK["next_chunk()<br/>min(driver_mtu, override_chunk_size, peer_mtu)"]

    NET["allblue-net (Dolphin)"] --> DRV
    DRV --> PACKETS["watch_packets: UDP datagrams or inbound packets"]
    DRV -- "watch: inbound bytes" --> HUB
    DRV -- "push_data(&[u8])" --> RING
    DRV -- "push_flow_control / notify_write_ready" --> GATE
    GATE --> CHUNK -- "write_packet(&[u8])" --> DRV
```

Key concurrency invariants enforced by `allblue-core`:

1. **Reentrant `WriteGate` & Lock-Free Driver Calls**: `WriteGate` tracks the owning `ThreadId` so synchronous driver callbacks can re-enter `Channel::write` on the same thread without deadlocking, while multi-threaded callers serialize cleanly per message. `FlowGate` releases its internal mutex before invoking `RawDriver::write_packet` or `FlowController::parse_flow_packet`.
2. **Reentrant `WatchHub` Teardown**: `WatchHub` increments per-entry `in_flight` counters and drops its registry mutex before firing callbacks or doorbells. External `unwatch` / `close` calls drain in-flight callbacks synchronously, while self-cancellation inside an active callback unwinds without deadlocking.
3. **RAII `WritePermit` Credit Safety**: `FlowGate::reserve` returns a `#[must_use] WritePermit`. If a slice is not committed via `WritePermit::write_packet`, `Drop` refunds the reserved credit only if the originating flow configuration has not been replaced.

---

## Exported API Reference

| Category | Exported Symbols |
| :--- | :--- |
| **Channel & Config** | `Channel`, `ChannelConfig`, `AsyncChannel` *(feature `async`)* |
| **Driver & Discovery Traits** | `RawDriver`, `InboundSink`, `DiscoveryBackend`, `DiscoverySink` |
| **Buffering & Slicing** | `RingBuffer`, `OverflowPolicy` (`DropOldest`, `Block`, `DropNewest`), `DEFAULT_RING_CAPACITY` (`65536`), `next_chunk` |
| **Flow Control** | `WriteMode` (`Default = 0`, `SinglePacket = 1`, `Chunked = 2`, `IvtFf03 = 3`, `CustomFlow = 1000`), `FlowController`, `FlowDecision`, `CustomFlowConfig`, `FlowGate`, `WritePermit` |
| **Watchers & Lifecycle** | `WatchHub`, `Watcher`, `StateWatcher`, `DeviceWatcher`, `ConnectionState` (`Connecting = 0`, `Connected = 1`, `Disconnecting = 2`, `Disconnected = 3`), `AtomicStateCell` |
| **Device Metadata** | `Transport` (`All = 0`, `Ble = 1`, `Classic = 2`, `Usb = 3`, `Serial = 4`), `ALLBlueDevice`, `DeviceDetail`, `BleDetail`, `ClassicDetail`, `UsbDetail`, `SerialDetail` |
| **Errors** | `Error`, `ErrorCode` (`InvalidArg = -1` .. `Internal = -10`), `Result<T>` |

---

## Usage Examples

### Implementing a Custom `RawDriver` with Broadcast-Tee Verification

```rust
use allblue_core::{
    Channel, ChannelConfig, InboundSink, RawDriver, Result, Transport, WriteMode,
};
use std::{
    any::Any,
    sync::{Arc, Mutex},
    time::Duration,
};

struct LoopbackDriver {
    sink: Arc<dyn InboundSink>,
    tx_log: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl RawDriver for LoopbackDriver {
    fn transport(&self) -> Option<Transport> {
        None
    }
    fn max_packet_size(&self) -> usize {
        64
    }
    fn is_write_ready(&self) -> bool {
        true
    }
    fn write_packet(&self, packet: &[u8]) -> Result<usize> {
        self.tx_log.lock().unwrap().push(packet.to_vec());
        // Echo back into InboundSink -> fans out to both Track A and Track B
        self.sink.push_data(packet);
        Ok(packet.len())
    }
    fn close(&self) -> Result<()> {
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn run_loopback() -> Result<()> {
    let tx_log = Arc::new(Mutex::new(Vec::new()));
    let log_clone = tx_log.clone();

    let ch = Channel::open_with(ChannelConfig::default(), move |sink| {
        Ok(Box::new(LoopbackDriver {
            sink,
            tx_log: log_clone,
        }))
    })?;

    // Open Track A watcher before writing
    let watcher = ch.watch();

    // 150-byte payload is automatically sliced into [64, 64, 22] packets
    let payload = vec![0x42u8; 150];
    ch.write(&payload, WriteMode::Chunked)?;
    assert_eq!(tx_log.lock().unwrap().len(), 3);

    // Track B receives all 150 bytes via read_exact
    let mut pulled = vec![0u8; 150];
    ch.read_exact(&mut pulled, Duration::from_secs(1))?;
    assert_eq!(pulled, payload);

    // Track A independently buffered the exact same 150 bytes
    let mut watched = vec![0u8; 150];
    assert_eq!(watcher.try_read(&mut watched)?, 150);
    assert_eq!(watched, payload);

    ch.close()
}
```

### Custom Flow-Control Protocol (`FlowController` + `CustomFlowConfig`)

```rust
use allblue_core::{
    Channel, CustomFlowConfig, FlowController, FlowDecision, Result, WriteMode,
};
use std::sync::Arc;

struct CreditFrameParser;

impl FlowController for CreditFrameParser {
    fn parse_flow_packet(&self, packet: &[u8]) -> FlowDecision {
        match packet {
            // 0xA5 <signed credit delta> <u16 LE peer MTU>
            [0xA5, delta, lo, hi, ..] => FlowDecision {
                credit_delta: i32::from(*delta as i8),
                new_mtu: Some(u16::from_le_bytes([*lo, *hi]) as usize),
            },
            _ => FlowDecision::default(),
        }
    }
}

fn configure_flow(ch: &Channel) -> Result<()> {
    ch.set_custom_flow(Some(CustomFlowConfig {
        initial_credits: 2,
        initial_mtu: Some(128),
        controller: Arc::new(CreditFrameParser),
    }))?;
    ch.write(b"credit-paced payload", WriteMode::CustomFlow)
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
