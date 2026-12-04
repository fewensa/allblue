![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-hid

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)
[![Safe Rust](https://img.shields.io/badge/unsafe-forbid-2da44e.svg)](https://github.com/fewensa/allblue/blob/main/rust/crates/allblue-hid/src/lib.rs)

> **ALLBlue Marine Codename — Anglerfish (Standalone Discrete HID)**: Flashes discrete `[report_id + payload]` Input, Output, and Feature reports in an independent `#![forbid(unsafe_code)]` crate without coalescing packet boundaries into byte streams.

`allblue-hid` is ALLBlue's standalone Human Interface Device crate for USB HID, Bluetooth Classic HID, and BLE HOGP peripherals across Windows, macOS, Linux, and Android.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **HID** *(Discrete HID reports)* | ✅ | — | ✅ | ✅ | ✅ |

---

## Why `allblue-hid` Is Strictly Decoupled from `allblue-core`

- **Preserved Packet Boundaries**: HID devices exchange discrete, fixed-schema `Input`, `Output`, and `Feature` reports keyed by a `report_id: u8` (`0x00` when unnumbered, `0x01..=0xFF` when numbered). Merging them into a continuous byte ring buffer would destroy framing boundaries.
- **Zero `allblue-core` & Zero Tokio Dependency**: CI enforces that `allblue-hid` never depends on `allblue-core` or `tokio`. It shares only low-level OS handle wrappers from [`allblue-pal`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-pal) and `futures-core` (`Stream` support on `HidWatcher`).
- **`#![forbid(unsafe_code)]`**: 100% safe Rust across the entire crate (`unwrap_used = "deny"`, `expect_used = "deny"`).

---

## Installation

```toml
[dependencies]
allblue-hid = "0.2"
```

---

## OS HID Backends & Normalized `report_id` Contract

Across every operating system — matching W3C WebHID — callers **always** pass `report_id: u8` (`0x00` if the HID report descriptor omits `0x85` Report ID tags, `0x01..=0xFF` otherwise) separately from pure payload bytes, and `ALLBlueHidInfo.max_*_report_len` always reports pure payload length excluding any report ID prefix:

| Target OS | Backend Implementation | Enumeration & Framing Normalization |
| :--- | :--- | :--- |
| **Windows** | Win32 `HidD` + `HidP` (`windows_hid`) | Enumerates `HidD_GetHidGuid` with `dwDesiredAccess = 0` so system-locked keyboards/mice still yield `UsagePage`, `Usage`, and `HidP_GetCaps` lengths; automatically pads/strips `byte[0]` (`report_id`) |
| **macOS** | `IOHIDManager` (`macos_iohid`) | Covers USB HID, Bluetooth Classic HID, and BLE HOGP on a dedicated background `CFRunLoop`, normalizing `report_id == 0` vs numbered `IOHIDDeviceSetReport` prefixes |
| **Linux** | `/sys/class/hidraw` + `/dev/hidraw*` (`linux_hidraw`) | Rootless sysfs + binary HID report descriptor parser (`UsagePage`, `Usage`, numbered flag, max report bytes) paired with `poll`, `read`/`write`, and `HIDIOCSFEATURE` / `HIDIOCGFEATURE` |
| **Android** | USB HID Interrupt & Control URBs (`android_hid`) | Claims `0x03` HID interfaces over a granted USB file descriptor (`SET_REPORT` / `GET_REPORT` control transfers + Interrupt IN/OUT) |
| **All Targets** | `ALLBlueHidDevice::open_custom` | Attaches any custom `HidTransport` implementation and returns `(ALLBlueHidDevice, HidInputSink)` for deterministic testing |

---

## Dual-Track Discrete Report Queues

Just like `ALLBlueChannel`, `ALLBlueHidDevice` splits arriving `Input` reports through a **Broadcast-Tee** so background `watch_input_reports()` subscribers never steal reports from `read_input_report()`:

```mermaid
flowchart LR
    DEV["OS HID Backend or HidInputSink::input(id, payload)"]
    TEE(("Discrete Report<br/>Broadcast-Tee"))
    TA["Track A · watch_input_reports()<br/>HidReportWatcher (Iterator + Stream)<br/>Yields HidReport { report_id, payload }"]
    TB["Track B · 256-Report DropOldest Queue<br/>read_input_report(&mut buf, timeout)<br/>clear_read_buffer() leaves Track A intact"]

    DEV --> TEE
    TEE --> TA
    TEE --> TB
```

---

## Exported API Summary

- **Device & Discovery**:
  - `ALLBlueHidDevice::devices(filter: Option<impl Fn(&ALLBlueHidInfo) -> bool>) -> HidResult<Vec<ALLBlueHidInfo>>`
  - `ALLBlueHidDevice::discover(filter: Option<impl Fn(&ALLBlueHidInfo) -> bool + Send + 'static>) -> HidResult<HidDeviceWatcher>`
  - `ALLBlueHidDevice::open(info: &ALLBlueHidInfo) -> HidResult<Self>`
  - `ALLBlueHidDevice::open_custom(driver: Arc<dyn HidTransport>) -> (Self, HidInputSink)`
- **Report I/O & Watchers**:
  - `write_output_report(&self, report_id: u8, data: &[u8]) -> HidResult<usize>`
  - `read_input_report(&self, buf: &mut [u8], timeout: Option<Duration>) -> HidResult<(u8, usize)>`
  - `clear_read_buffer(&self) -> HidResult<()>`
  - `send_feature_report(&self, report_id: u8, data: &[u8]) -> HidResult<()>`
  - `get_feature_report(&self, report_id: u8, buf: &mut [u8]) -> HidResult<usize>`
  - `watch_input_reports(&self) -> HidReportWatcher` *(`Iterator<Item = HidReport>` + `futures_core::Stream`)*
  - `close(&self) -> HidResult<()>`
- **Metadata & Errors**: `ALLBlueHidInfo`, `HidBusType` (`Unknown`, `Usb`, `Bluetooth`, `BleHogp`), `HidReport` (`report_id: u8`, `payload: Arc<[u8]>`), `HidWatcher<T>`, `HidReportWatcher`, `HidDeviceWatcher`, `HidTransport`, `HidInputSink`, `HidError`, `HidErrorCode`, `HidResult<T>`.

---

## Usage Examples

### Filtering Vendor-Defined HID Collections & Exchanging Reports

```rust
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo, HidResult};
use std::time::Duration;

fn exchange_vendor_reports() -> HidResult<()> {
    // Match vendor ID 0x1209 on vendor-defined Usage Page 0xFF00
    let matches = ALLBlueHidDevice::devices(Some(|d: &ALLBlueHidInfo| {
        d.vid == 0x1209 && d.usage_page == 0xFF00
    }))?;
    let Some(info) = matches.first() else {
        return Ok(());
    };

    let hid = ALLBlueHidDevice::open(info)?;

    // Track A: background Input report watcher (Iterator + futures_core::Stream)
    let mut watcher = hid.watch_input_reports();
    std::thread::spawn(move || {
        for report in &mut watcher {
            let _ = (report.report_id, report.payload.len());
        }
    });

    // Feature report round-trip (Report ID = 0x02)
    hid.send_feature_report(0x02, &[0x01, 0x64, 0x00])?;
    let mut feature_buf = vec![0u8; info.max_feature_report_len.max(64)];
    let _feat_len = hid.get_feature_report(0x02, &mut feature_buf)?;

    // Output report + Track B Input report read (Report ID = 0x01)
    hid.clear_read_buffer()?;
    hid.write_output_report(0x01, &[0xA0, 0x01, 0x02, 0x03])?;

    let mut input_buf = vec![0u8; info.max_input_report_len.max(64)];
    let (_report_id, _len) = hid.read_input_report(&mut input_buf, Some(Duration::from_secs(2)))?;

    hid.close()
}
```

### Hardware-Free Testing with `ALLBlueHidDevice::open_custom`

```rust
use allblue_hid::{ALLBlueHidDevice, HidResult, HidTransport};
use std::{sync::Arc, time::Duration};

struct MockHid;

impl HidTransport for MockHid {
    fn output(&self, _id: u8, data: &[u8]) -> HidResult<usize> {
        Ok(data.len())
    }
    fn send_feature(&self, _id: u8, _data: &[u8]) -> HidResult<()> {
        Ok(())
    }
    fn get_feature(&self, _id: u8, buf: &mut [u8]) -> HidResult<usize> {
        buf[0] = 0x7F;
        Ok(1)
    }
}

fn test_custom_hid() -> HidResult<()> {
    let (dev, sink) = ALLBlueHidDevice::open_custom(Arc::new(MockHid));
    let mut watcher = dev.watch_input_reports();

    sink.input(0x05, &[0x11, 0x22, 0x33])?;

    let mut buf = [0u8; 8];
    let (id, len) = dev.read_input_report(&mut buf, Some(Duration::from_millis(50)))?;
    assert_eq!((id, &buf[..len]), (0x05, &[0x11, 0x22, 0x33][..]));

    let watched = watcher.next().unwrap();
    assert_eq!((watched.report_id, &*watched.payload), (0x05, &[0x11, 0x22, 0x33][..]));
    dev.close()
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Observe HID discovery

```rust
use allblue_hid::{ALLBlueHidDevice as Hid, ALLBlueHidInfo, HidResult};

fn observe() -> HidResult<()> {
    let mut activity = Hid::watch_discovery_state()?;
    let current = activity.next();
    let devices = Hid::discover(None::<fn(&ALLBlueHidInfo) -> bool>)?;
    // The watcher yields changes after the current value.
    // Other discovery subscribers keep using the same monitor.
    drop(devices);
    activity.stop();
    Ok(())
}
```

A snapshot leaves discovery activity unchanged. Use the discovery watcher's `into_results()` stream to receive a terminal provider error. Linux, macOS, Windows and Android have native HID arrival providers.

### Bounded open

Use the selected collection throughout acquisition. The timeout includes every
attempt and delay. The default `ALLBlueHidDevice::open(&info)` makes one attempt.

```rust
use allblue_hid::{ALLBlueHidDevice, ALLBlueHidInfo, HidResult, OpenRetry};
use std::time::Duration;

fn open(info: &ALLBlueHidInfo) -> HidResult<ALLBlueHidDevice> {
    ALLBlueHidDevice::open_with_retry(info, OpenRetry {
        max_attempts: 2,
        delay: Duration::from_millis(300),
        timeout: Duration::from_secs(8),
    })
}
```

For cancellation or an Android grant flow, create a `HidOpenControl` before
preparing access and use the same control for the selected collection or granted
file descriptor. A custom device attaches its existing transport once.
