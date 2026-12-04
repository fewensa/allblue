![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-ble

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)

> **ALLBlue Marine Codename — Flying Fish (BLE GATT Central)**: Skims across low-energy radio waves in agile bursts with dynamic `ATT_MTU - 3` slicing, OS write-queue backpressure, and `IvtFf03` credit flow.

`allblue-ble` is the cross-platform Bluetooth Low Energy GATT Central driver crate for ALLBlue, unifying peripheral scanning, GATT service/characteristic resolution, CCCD subscription ordering, and dynamic PDU pacing across Windows, macOS, iOS, Linux, and Android.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ | ✅ | ✅ |

---

## When to Depend on `allblue-ble` Directly

- **Depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue)** for standard application code using `ALLBlue::open`, `ALLBlue::devices`, and `ALLBlue::discover`.
- **Depend on `allblue-ble` directly** when building BLE-only tools, testing GATT state machines against `MockBleBackend` or a custom `BleBackend`, inspecting `resolve_gatt_profile` directly, or extracting hardware MAC addresses from manufacturer payloads via `MacExtractor`.

### Safety & Runtime Guarantees

- `#![forbid(unsafe_code)]` across `config`, `discovery`, `driver`, `mac_parser`, `profile_resolver`, and `backend::linux_bluez` (and crate-wide on Windows and Linux).
- `#![deny(unsafe_code)]` at the crate root with `unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`, and `clippy::unwrap_used = "deny"` where Apple `objc2` and Android JNI bridges interface with the OS.
- **Zero Tokio**: blocking D-Bus `poll` + `WakePipe` on Linux, dedicated serial GCD queue on Apple, WinRT event handlers on Windows, and a single-in-flight GATT queue on Android.

---

## Installation & Cargo Features

```toml
[dependencies]
allblue-ble = "0.2"

# Enable futures_core::Stream on DeviceWatcher and Channel watchers:
# allblue-ble = { version = "0.2", features = ["async"] }
```

| Feature | Default | Description |
| :--- | :---: | :--- |
| *(none)* | Yes | Synchronous `BleChannelDriver`, `devices`, `discover` (`Iterator`), `resolve_gatt_profile`, and `MacExtractor` |
| `async` | No | Forwards `allblue-core/async` so `DeviceWatcher`, `Watcher`, and `StateWatcher` implement `futures_core::Stream` |

---

## OS GATT Backends (`allblue_ble::backend`)

| Target OS | Backend Type | Native Mechanism & Backpressure Strategy |
| :--- | :--- | :--- |
| **Windows 10/11** | `WindowsWinrtBackend` | `BluetoothLEAdvertisementWatcher` scan-response merging, `GattSession` (`MaintainConnection = true`) with live `MaxPduSizeChanged` tracking, and `BluetoothCacheMode::Uncached` discovery |
| **macOS & iOS** | `AppleCbBackend` | `CBCentralManager` on a dedicated serial GCD queue (`io.allblue.ble`); tracks `canSendWriteWithoutResponse` + `peripheralIsReadyToSendWriteWithoutResponse:` with zero-CPU `Condvar` sleep |
| **Linux** | `LinuxBluezBackend` | Synchronous BlueZ D-Bus client with `AcquireWrite` / `AcquireNotify` kernel `SOCK_SEQPACKET` fast path and automatic `WriteValue` / `StartNotify` fallback |
| **Android** | `AndroidJniBackend` | `io.allblue.android.ALLBlueBleBridge` (`TRANSPORT_LE`, `requestMtu(517)`, strict single-in-flight `GattOp` queue, API 33+ `writeCharacteristic` overload, deterministic `gatt.close()`) |
| **All Targets** | `MockBleBackend` | Deterministic in-memory GATT peripheral for CI testing of MTU changes, credit starvation, and link loss |

---

On Apple platforms, a one-shot read of a subscribed characteristic temporarily disables its notifications. CoreBluetooth acknowledges the pause before the read and acknowledges restoration before the call succeeds. A peripheral can omit updates while its notifications are disabled. The caller's timeout still bounds the wait.

### Bounded writes and notification-preserving reads

Use `allblue::Channel::write_ble_with_control` or
`BleChannelDriver::write_characteristic_with_control` on WinRT and CoreBluetooth.
The common write report observes the last packet handoff on CoreBluetooth and WinRT. Without-response writes confirm host acceptance. With-response writes confirm the peer's ATT acknowledgement. Cancelling after submission can leave the attempted packet's delivery unknown. The report retains the confirmed prefix and unsent suffix. CoreBluetooth keeps the outstanding acknowledgement slot reserved until its delegate callback arrives, and WinRT cancels only the admitted operation. A new write has its own cutoff.

The current Android bridge observes handoff when the OS accepts the last GATT
write. A cancellation after handoff leaves that packet's delivery unknown until
the platform callback arrives. The connection keeps its GATT write slot until
that callback, so a late callback cannot complete the next write. Older Android
bridges can still write and report completion, with no submission notification.

Pass a `WriteControl::new(deadline)` with an absolute `Instant`. Clone it before
the call to cancel that write from another thread. One control applies to the
entire message, including waiting for the channel's write turn, flow credits, OS
readiness, and any acknowledgement. Create a fresh control for each message.
`Timeout` and `Cancelled` leave the channel and its subscriptions open.
`Disconnected` reports link loss. Success for a write without response means
the OS accepted the bytes, and success with response includes a GATT acknowledgement.

After an interrupted write, `Error::bytes_written()` reports the confirmed prefix.
If `Error::delivery_unknown()` is true, the packet in flight might also have reached
the peer. Retry that packet only if the device protocol makes a duplicate safe.
WinRT requests cancellation on the individual async operation. The Windows
stack can still serialize requests on one ATT bearer. CoreBluetooth can skip a
queued write before submission, and Apple exposes no individual write
cancellation after submission. A submitted write that fails or is interrupted can
have reached the device. CoreBluetooth holds its acknowledgement slot until the
callback drains or the link closes. A second controlled write on that
characteristic that expires while queued reports zero confirmed bytes and known
non-submission. Its old queue entry cannot submit when the first reply arrives.
After the slot drains, start a fresh operation. Other characteristics have their
own acknowledgement slots, while the operating system or ATT bearer can still
delay their writes. Without-response success means OS acceptance. Use a peer
trace to establish receipt. The Linux BlueZ backend returns `Unsupported` for
controlled writes.

Use `BleChannelDriver::begin_read` on CoreBluetooth to start a single read and call
`BleReadOperation::wait(slice)` as often as needed. `Ok(None)` means the slice
expired and the read can still complete on the next wait. For a subscribed
characteristic, choose `BleReadPolicy::MatchResponsePrefix(prefix)` only if the
device protocol guarantees that exactly one reply begins with that prefix and
that notifications never do. Other values continue through the notification path.
`BleReadPolicy::PreserveNotifications` returns `Unsupported` on a subscribed
characteristic before submitting a read. Both policies leave notifications enabled.

For a deadline that includes time on the native queue, use
`BleConnection::begin_read_with_control` or
`BleChannelDriver::begin_read_with_control` with a fresh `BleReadControl`.
Pass `None` to read an unsubscribed characteristic, or a `BleReadMatcher`
when the peripheral protocol identifies the reply by a byte pattern at a known
offset and, optionally, by exact frame length. Use `matcher.matches(bytes)`
to check expected reply and notification captures before configuring a
protocol. The production matcher leaves unmatched bytes on the notification
path and runs without calling application code on the delegate queue.

A returned handle can still report native admission errors on the first wait,
including `Unsupported` for a subscribed characteristic with no matcher and
`Busy` for a characteristic holding a prior callback slot. A short wait can
return `Ok(None)` and the operation remains available. The operation deadline
returns `Timeout` and `control.cancel()` returns `Cancelled` to the waiter.
Clone the control to cancel from another thread. Dropping the controlled read
handle also abandons the wait. The terminal result remains available on a
controlled handle, and an observed link loss completes a pending read with its
disconnect error.

A submitted CoreBluetooth read retains its slot after cancellation or expiry
until its identifiable reply drains or the link closes. An error for an
unsubscribed read is attributable to that read. A payload-less error during
a matched subscribed read goes through the notification error path because the
origin is ambiguous. If no identifiable reply follows, the same characteristic
remains busy until the link closes. Opt-in operations require a delegate owned
by ALLBlue. Keep reads, subscription changes, and writes on the affected
characteristics inside ALLBlue while using these operations.

#### Physical compatibility checks

Use a Windows or macOS central, its normal Bluetooth permissions, a peer that
can hold GATT replies and emit notifications independently, and an ATT trace or
timestamped peer log. Record the ALLBlue commit, OS build, adapter, firmware,
and both the application and native timestamps. The repository's
[hardware bench guide](../../../tests/hil-hardware/README.md) describes the
fixture controls. Use the actual target peripheral to verify its reply framing.

1. With an active subscription, submit acknowledged write A with a 250 ms budget
   and withhold the peer response for more than 1 s. Verify timeout by 500 ms
   including scheduling allowance, unknown delivery, and continued notification
   delivery. On WinRT, try B on the same connection with a fresh 250 ms budget and
   correlate its result with its own operation and peer trace. A serialized
   bearer can delay B. On CoreBluetooth, expect a same-characteristic B to wait
   for A's callback and possibly expire before submission. After the delayed
   callback, submit a fresh write and check its actual acknowledgement. Repeat
   with explicit cancellation, disconnect, and without-response backpressure.
   An absent readiness stall makes the without-response trial inconclusive.
2. On macOS, subscribe to a Read+Notify characteristic and send N0. Start a
   controlled read with a one-second deadline and a verified matcher. Hold R
   for at least 50 ms, deliver N1 while pending, wait in slices, then reply with
   R and send N2. Check N0, N1, N2 exactly once and in order, only R returned,
   and no intervening CCCD writes. Repeat with cancellation or expiry, release
   the late reply, and verify that a fresh read receives only its own reply.
   Disconnect during another pending read. Without a verified discriminator,
   check that a subscribed controlled read returns `Unsupported` with the
   subscription intact.

Hosted Windows tests exercise the production WinRT wait with a controllable
`IAsyncOperation`, including `Cancel()`, late completions and reuse of the
same channel. The callback tests do not establish physical ATT progress or a
reply format for a deployed device.

With the IVT profile, `watch_packets` reports both the FF03 credit frame and the FF01 application packet with their characteristic UUIDs. Ordinary byte reads and byte watchers receive the FF01 payload.

## GATT Profile Resolution & CCCD Ordering

`resolve_gatt_profile` matches discovered services against `BleProfile` (`3..=999` reserved for future built-ins) and enforces race-free CCCD (`0x2902`) subscription order in `BleChannelDriver::open`:

```mermaid
flowchart LR
    CONN["backend.connect()"]
    RES["resolve_gatt_profile()<br/>Auto (0) · IvtFf00 (1)<br/>FscUart (2) · Custom (1000)"]
    FLOW["1. Subscribe flow_uuid CCCD<br/>-> InboundSink::push_flow_control<br/>(Captures initial credit & MTU burst)"]
    DATA["2. Subscribe notify_uuid CCCD<br/>-> InboundSink::push_data"]
    CH["Connected allblue_core::Channel<br/>max_packet_size = (MTU - 3).clamp(20, 512)"]

    CONN --> RES --> FLOW --> DATA --> CH
```

| `BleProfile` | Discriminant | Service / Characteristic Resolution Rules |
| :--- | :---: | :--- |
| `BleProfile::Auto` | `0` | Probes `0xFF00` -> `FscUart` (`49535343-fe7d-4ae5-8fa9-9fafd205e455`) -> Nordic NUS (`6e400001-b5a3-f393-e0a9-e50e24dcca9e`) -> first non-system (`!0x1800/0x1801/0x180a/0x180f`) writable + notifiable service |
| `BleProfile::IvtFf00` | `1` | Service `0xFF00`, notify `0xFF01`, write-without-response `0xFF02`, optional flow `0xFF03`. Selects `WriteMode::IvtFf03` when `0xFF03` exists, and **automatically falls back to `WriteMode::Chunked`** when `0xFF03` is absent |
| `BleProfile::FscUart` | `2` | Service `49535343-fe7d-4ae5-8fa9-9fafd205e455` (`RX ...9bb3` + `TX ...9616`, or legacy single bidirectional characteristic `...a60318`) |
| `BleProfile::Custom` | `1000` | Matches caller's `CustomProfile { service_uuid, write_uuid, notify_uuid, flow_uuid, write_property }` (rejecting identical `flow_uuid` and `notify_uuid`) |

---

## Exported API Summary

- **Endpoint & UUIDs**: `BleEndpoint::new(device_id)`, `BleProfile`, `CustomProfile`, `Uuid` (`Uuid::assigned(u32)` and `FromStr` for 4-, 8-, or 36-char hex UUIDs), `WritePropertyMode` (`Auto`, `WithoutResponse`, `WithResponse`), `BleDetail`.
- **Driver & Traits**: `BleChannelDriver` (`open`, `profile`, `negotiated_mtu`, `read_rssi`), `BleBackend`, `BleConnection`, `NotificationHandler`, `backend::default_backend()`, `backend::MockBleBackend`.
- **Discovery & MAC Extraction**: `devices(&dyn BleBackend, Option<DeviceFilter>)`, `discover(&dyn BleBackend, Option<DeviceFilter>)`, `Advertisement`, `BleDeviceExt::to_endpoint`, `DeviceFilter`, `ScanSink`, `MacAddress`, `MacExtractor` (`StandardBigEndian`, `ReversedLittleEndian`, `PrefixFiltered`, `Custom`).
- **Profile Resolver**: `resolve_gatt_profile`, `DiscoveredService`, `Characteristic`, `ResolvedProfile`.

---

## Usage Examples

### Opening a Native BLE Channel with `BleProfile::IvtFf00` & Querying RSSI

```rust
#[cfg(any(target_os = "linux", windows, target_vendor = "apple", target_os = "android"))]
fn send_ble_job(device_id: &str, payload: &[u8]) -> allblue_core::Result<()> {
    use allblue_ble::{backend::default_backend, BleChannelDriver, BleEndpoint, BleProfile};
    use allblue_core::WriteMode;
    use std::time::Duration;

    let backend = default_backend();
    let mut ep = BleEndpoint::new(device_id);
    ep.profile = BleProfile::IvtFf00;
    ep.connect_timeout = Duration::from_secs(10);

    // Automatically uses WriteMode::IvtFf03 if 0xFF03 is present, or Chunked if absent
    let ch = BleChannelDriver::open(&backend, ep)?;

    if let Some(ble) = ch.driver_as::<BleChannelDriver>() {
        let _mtu = ble.negotiated_mtu();
        let _rssi = ble.read_rssi().ok();
    }

    ch.write(payload, WriteMode::Default)?;
    ch.close()
}
```

### Custom GATT Service UUIDs (`BleProfile::Custom`)

```rust
use allblue_ble::{BleEndpoint, BleProfile, CustomProfile, Uuid, WritePropertyMode};

fn build_nus_endpoint(device_id: &str) -> allblue_core::Result<BleEndpoint> {
    let mut ep = BleEndpoint::new(device_id);
    ep.profile = BleProfile::Custom;
    ep.custom_profile = Some(CustomProfile {
        service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".parse::<Uuid>()?,
        write_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".parse::<Uuid>()?,
        notify_uuid: Some("6e400003-b5a3-f393-e0a9-e50e24dcca9e".parse::<Uuid>()?),
        flow_uuid: None,
        write_property: WritePropertyMode::WithoutResponse,
    });
    Ok(ep)
}
```

### Parsing Hardware MAC Addresses from Manufacturer Data (Apple CoreBluetooth)

On macOS and iOS where `CBPeripheral.identifier` masks the radio `BD_ADDR`, `MacExtractor` recovers embedded MAC bytes from `BleDetail.manufacturer_data`:

```rust
use allblue_ble::{BleDetail, MacAddress, MacExtractor};

fn extract_embedded_mac(name: Option<&str>, detail: &BleDetail) -> Option<MacAddress> {
    let extractor = MacExtractor::ReversedLittleEndian { offset: 0 };
    detail
        .manufacturer_data
        .iter()
        .find_map(|(company_id, bytes)| extractor.extract(name, *company_id, bytes))
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

## Observing and selecting a BLE connection

`allblue::ble::adapter_state()` queries the platform without starting discovery or a permission request. `watch_adapter_state()` returns an initial observation followed by distinct sampled values. Use `next(timeout)` to read, and drop or cancel the observer to finish. On Apple, undetermined authorization gives `Unknown`. A physical address is separate from the openable device ID. CoreBluetooth peripheral IDs are UUIDs.

```rust
use allblue::{ALLBlue, ble::{BleEndpoint, BleProfileCandidate, BleUuidMatch, Uuid}};
use std::time::Duration;

let mut ep = BleEndpoint::new(device_id);
ep.profile_candidates = vec![BleProfileCandidate {
    service: BleUuidMatch::prefix("0000fff0-")?,
    write: BleUuidMatch::exact("fff1")?,
    notify: Some(BleUuidMatch::exact("fff2")?),
    flow: None,
}];
ep.inter_chunk_delay = Duration::from_millis(8);
ep.preferred_mtu = Some(247);
ep.write_stall_timeout = Some(Duration::from_secs(3));
let channel = ALLBlue::open(ep)?;
let ble = channel.ble().unwrap();
let selected = ble.profile_info()?;
let limits = ble.mtu()?;
let battery = ble.read_characteristic(Uuid::assigned(0x2a19), None, Duration::from_secs(2))?;
channel.close()?;
```

With automatic selection, the first complete candidate wins. All selectors in a candidate refer to one service. An explicit service configuration or preset takes precedence. Exact matches expand standard 16- and 32-bit UUIDs. Prefix and pattern selectors match the lowercase canonical UUID including hyphens; `?` matches one character and `*` any sequence. Required characteristic properties are checked first. More than one valid assignment for the selected candidate is an ambiguity error.

Pacing applies between successful data submissions within a single write. Zero delay preserves the existing sender schedule. Closing or cancelling an operation wakes a paced sender. Credit starvation defaults to waiting for credits; a configured stall timeout bounds each wait. Opt-in fallback continues from the unsent suffix. Peer announcements remain separate from observed ATT MTU and OS write payload limits. Apple supplies a maximum write payload and does not expose ATT MTU or a negotiated-MTU change event. C callers can read an ATT value once with a 512-byte buffer; retrying the raw read performs another device operation.
