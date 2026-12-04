![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-classic

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)

> **ALLBlue Marine Codename — Sharktooth (Bluetooth Classic SPP & MFi)**: A sustained BR/EDR cruiser streaming full-duplex bytes over RFCOMM Serial Port Profile sockets and Apple MFi `ExternalAccessory` sessions.

`allblue-classic` provides the Bluetooth Classic transport backend for ALLBlue, bridging RFCOMM (`0x1101` and custom 128-bit service UUIDs) on Windows, Linux, macOS, and Android alongside Apple MFi `EASession` streams on iOS and macOS.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | — | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi ExternalAccessory)* | — | ✅ | ✅ | — | — |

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
allblue-classic = "0.2"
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

## Windows Classic discovery

The default Windows scan uses `BluetoothFindFirstDevice` with inquiry enabled and
publishes the collected batch. Its configured inquiry timeout is one 1.28-second
unit. Time to delivery also includes enumeration and service lookup. Stopping the
watcher prevents further callbacks after stop returns, even if an inquiry is still
returning. `discover_with_options` with `include_cached: false` returns
`Unsupported` on Windows because the batch does not establish a fresh sighting
for each device.

### Incremental WinRT discovery

Use `WindowsRfcomm::start_incremental_discovery` when you need incremental
Windows Classic AssociationEndpoint records with WinRT IDs.

```rust,no_run
# #[cfg(windows)]
# fn main() -> allblue_core::Result<()> {
use allblue_classic::backend::windows_rfcomm::{
    WindowsClassicDiscoveryOptions, WindowsClassicEvent, WindowsRfcomm,
};
use std::time::{Duration, Instant};

let mut options = WindowsClassicDiscoveryOptions::new(Instant::now() + Duration::from_millis(750));
options.paired_only = true;
let scan = WindowsRfcomm.start_incremental_discovery(options, |result| {
    if let Ok(WindowsClassicEvent::Added(observation)) = result {
        println!("{} {:?}", observation.device.id, observation.provenance);
    }
})?;
// Keep scan alive while the application consumes events.
# std::thread::sleep(Duration::from_millis(750));
scan.stop();
# Ok(())
# }
# #[cfg(not(windows))]
# fn main() {}
```

- The provider watches a single Classic AssociationEndpoint query with paired and
  unpaired selectors. Windows documents that its unpaired selector requests
  scanning. The Add and Update records supply the saved
  `DeviceInformation.Id()` directly. No per-address WinRT lookup or synchronous
  Win32 enumeration is needed to deliver it. IDs from paired inventory and later
  changes use the same WinRT identity. Legacy discovery uses MAC IDs and
  `ClassicEndpoint::new` accepts both address spellings.
- The watcher delivers initial records as they arrive, including cached records.
  `include_initial: false` suppresses delivery of that phase while retaining
  metadata needed to interpret later changes. `WatcherChange` includes local
  name and pairing changes and can still describe a cached device. The
  `received_at` field is callback entry time. It does not timestamp an air packet.
- `paired_only` applies to initial and later rows. Pairing information must be
  available before delivery. A pairing or name update keeps the same ID. A peer
  that leaves the pairing filter emits `Removed`. AssociationEndpoint records
  carry no SPP service validation or radio signal strength in this API.
- Deadline checks cover arrival and callback dispatch. A callback already
  running at the deadline can finish. `stop()` fences later application
  callbacks and stops the native watcher asynchronously. Keep callbacks short
  so they do not consume the delivery window. Provider errors arrive through
  the callback while the window is open.

Strict current-inquiry discovery requires a controller observation with an
inquiry association. The supported runtime APIs evaluated here lack that
contract. WinRT `Added` and `Updated` can report inventory and status changes.
Winsock inquiry can return cached results. `GUID_BLUETOOTH_RADIO_IN_RANGE` can
report discovery, name, class, connection state, and remembered-state changes
without a scan identifier or sighting timestamp. Bluetooth Virtual Sniffer can
capture HCI results for hardware validation. It is a diagnostic tool.
[WinRT DeviceWatcher](https://learn.microsoft.com/en-us/uwp/api/windows.devices.enumeration.devicewatcher)
[WinRT pairing selector](https://learn.microsoft.com/en-us/uwp/api/windows.devices.bluetooth.bluetoothdevice.getdeviceselectorfrompairingstate)
[Winsock device inquiry](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-and-wsalookupservicebegin-for-device-inquiry)
[Win32 inquiry parameters](https://learn.microsoft.com/en-us/windows/win32/api/bluetoothapis/ns-bluetoothapis-bluetooth_device_search_params)
[Windows radio notifications](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-and-wm-devicechange-messages)
[Bluetooth Virtual Sniffer](https://learn.microsoft.com/en-us/windows-hardware/drivers/bluetooth/testing-btp-tools-btvs)

Hosted tests inject watcher records into the production dispatch path. To measure
hardware timing, correlate a BR/EDR HCI inquiry response with an application
`Added` carrying the historical WinRT ID, within the same 750 ms scan window.
Repeat with a paired peer, an unpaired peer, and a quiet cached peer. Check
saved-ID and MAC connections separately. An inquiry response first seen after
the window does not exercise prompt delivery.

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

### MFi accessory setup

Declare the app's protocols in `UISupportedExternalAccessoryProtocols`. Subscribe
before reading the connected snapshot so attachments and removals during selection
are queued. Each notification includes the connection ID and advertised protocols.
On iOS call the picker off the main thread while the app runs its UI loop. The
default deadline is 60 seconds. A timeout ends the caller's wait; iOS retains
control of the system picker until the user finishes.

```rust,ignore
let changes = classic::watch_accessories()?;
classic::show_accessory_picker()?;
let devices = ALLBlue::devices(Transport::Classic, None)?;
let selected = devices.iter().find(|d| d.id == selected_id).ok_or_else(Error::disconnected)?;
let mut endpoint = ClassicEndpoint::new(&selected.id);
endpoint.mfi_protocol = Some(declared_protocol.to_owned());
let channel = ALLBlue::open(endpoint)?;
channel.close()?;
changes.stop();
```

A successful picker also covers an already connected accessory. Refresh the
snapshot and use the exact ID chosen by the app. Cancellation returns
`Cancelled`, an unsuccessful search returns `NotFound`, and absent protocol
declarations return `Permission`. Native macOS can observe attachments and
open MFi protocols. Apple's picker availability lists iOS and Mac Catalyst.
Other native hosts return `Unsupported` for ExternalAccessory operations.
[Picker availability](https://developer.apple.com/documentation/externalaccessory/eaaccessorymanager/showbluetoothaccessorypicker(withnamefilter:completion:))
· [Notifications](https://developer.apple.com/documentation/externalaccessory/eaaccessorymanager/registerforlocalnotifications())

### Classic pairing providers

The shared access dispatcher passes a Classic endpoint and one operation deadline
to the platform provider. Querying Pair is passive. Requesting Pair, or opening
a secure endpoint interactively, can start an OS bond. A ready result keeps
the caller's exact target. On iOS, refresh the connected list after the accessory
picker and choose the app's intended connection ID and MFi protocol.

| Host | Interaction and identity |
| --- | --- |
| Android | Uses `BluetoothDevice.createBond()` and listens for `ACTION_BOND_STATE_CHANGED` for the target MAC. Android owns the PIN dialog. A transition back to unbonded has no public reason in API 35 and is reported as unknown. The wait ends at the deadline and unregisters the receiver. |
| Windows | Uses the matching Classic association endpoint. The default uses WinRT pairing. A per-request handler registers only on that endpoint's custom pairing object and answers each PIN/confirmation deferral once. |
| Linux | Uses the exact BlueZ Device1 object. The default uses the system agent. An optional caller handler registers a KeyboardDisplay agent on a private D-Bus connection for this request. It checks the daemon owner and peer object path on every challenge. |
| macOS | The system pairing panel filters by the target address. A caller handler uses an IOBluetoothDevicePair delegate scoped to one pair. MFi endpoints use the attached accessory and declared protocol. |
| iOS | ExternalAccessory provides system selection for declared MFi protocols. Access is ready only when the target is present and the protocol matches. |
| Web / MiniApp | Browser Web Bluetooth exposes GATT. The WeChat, UniApp and Taro host BLE APIs expose low-energy discovery and GATT connection, without Classic bonding, RFCOMM or ExternalAccessory operations. |

Per-request handlers run synchronously. Return one answer for the challenge and
keep the handler bounded by the request deadline. The providers discard replies
after expiry. OS-owned dialogs can outlive a caller timeout. Physical pairing
and accessory I/O require a compatible host and peripheral.

[Android bonding](https://developer.android.com/reference/android/bluetooth/BluetoothDevice#createBond())
· [WinRT custom pairing](https://learn.microsoft.com/en-us/uwp/api/windows.devices.enumeration.deviceinformationcustompairing)
· [BlueZ Device](https://bluez.readthedocs.io/en/latest/device-api/)
· [BlueZ Agent](https://bluez.readthedocs.io/en/latest/agent-api/)
· [Apple device pairing](https://developer.apple.com/documentation/iobluetooth/iobluetoothdevicepair)
· [Web Bluetooth](https://webbluetoothcg.github.io/web-bluetooth/)
· [WeChat BLE](https://developers.weixin.qq.com/miniprogram/en/dev/api/device/bluetooth-ble/wx.createBLEConnection.html)
