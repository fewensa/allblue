![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-usb

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)

> **ALLBlue Marine Codename — Remora (USB Bulk, Vendor & Printer)**: Latches directly onto any USB host — including inbox Windows `usbprint.sys` printer queues — with zero kernel driver replacement.

`allblue-usb` is the cross-platform USB Bulk, Vendor (`0xFF`), IEEE-1284 Printer (`0x07`), and CDC-Data (`0x0A`) transport crate for ALLBlue across Windows, Linux, macOS, and Android USB Host (OTG).

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | — | ✅ | ✅ | ✅ |

---

## When to Depend on `allblue-usb` Directly

- **Depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue)** for multi-transport applications using `ALLBlue::open`, `ALLBlue::devices`, and `ALLBlue::discover`.
- **Depend on `allblue-usb` directly** when building USB-only tools, calling `open_usb(endpoint)` without Bluetooth/Serial dependencies, testing against `MockUsbBackend`, or inspecting Bulk interface selection with `backend::select_endpoints`.

### Safety & Runtime Guarantees

- `config.rs`, `discovery.rs`, `driver.rs`, and `windows_auto.rs` enforce **`#![forbid(unsafe_code)]`**.
- Low-level Win32 `SetupAPI` / `usbprint.sys` and Linux/Android `usbfs` modules enforce `unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- **Zero Tokio**: desktop async URB submission uses `nusb` + `futures-lite` on dedicated worker threads; Windows `UsbPrint` uses `Win32OverlappedStream` (`CancelIoEx` + blocking `GetOverlappedResult` DMA teardown).

---

## Installation & Cargo Features

```toml
[dependencies]
allblue-usb = "0.2"

# Optional libusb-1.0 compatibility backend (libusbK / UsbDk filter environments):
# allblue-usb = { version = "0.2", features = ["libusb"] }
```

| Feature | Default | Dependencies Added | Description |
| :--- | :---: | :--- | :--- |
| *(none)* | Yes | Pure Rust (`nusb` on desktop) | Windows `UsbPrint` + `WinUSB`, Linux `usbfs`, macOS `IOKit`, and Android `usbfs` FD handoff with zero C library dependencies |
| `libusb` | No | `rusb` (`0.9`) | Enables `UsbBackend::Libusb` and adds `libusb` as Stage 3 of `UsbBackend::Auto` on Windows |

---

## Windows Driverless Triple-Probe & Cross-Platform Dispatch

Calling `open_usb(endpoint)` with `UsbBackend::Auto` on Windows automatically probes three driver stacks in order — preserving inbox Windows print queues while supporting custom vendor interfaces:

```mermaid
flowchart TD
    OPEN["open_usb(UsbEndpoint)"]
    AFD{"android_fd.is_some()?<br/>(Android / Linux)"}
    URB["backend::android_fd<br/>dup(fd) + USBDEVFS_SUBMITURB"]
    WIN{"Target OS?"}
    P1["1. WindowsUsbPrintDriver<br/>GUID_DEVINTERFACE_USBPRINT<br/>SetupAPI + CfgMgr32 + OVERLAPPED"]
    P2["2. NativeUsbBackend (nusb)<br/>Native WinUSB Bulk IN/OUT URBs"]
    P3["3. LibusbBackend (feature = 'libusb')<br/>libusb-1.0 / libusbK / UsbDk"]
    DIAG["Aggregated Diagnostics<br/>Detects usbser.sys COM binding,<br/>permission errors, or absent hardware"]
    NUSB["NativeUsbBackend (nusb)<br/>Linux usbfs (auto-detach kernel driver)<br/>macOS IOKit"]

    OPEN --> AFD
    AFD -- "Yes" --> URB
    AFD -- "No" --> WIN
    WIN -- "Windows (Auto)" --> P1
    P1 -- "Not UsbPrint" --> P2
    P2 -- "Not WinUSB" --> P3
    P3 -- "Failed" --> DIAG
    WIN -- "Linux / macOS (Auto)" --> NUSB
```

### Automatic Bulk Interface Ranking (`select_endpoints`)

When `interface_number`, `in_endpoint` (`0x81..=0x8F`), or `out_endpoint` (`0x01..=0x0F`) are left as `None`, `select_endpoints` ranks candidate interfaces deterministically:
1. Class `0x07` *(IEEE-1284 Printer)*
2. Class `0xFF` *(Vendor-Specific)*
3. Class `0x0A` *(CDC-Data)*
4. Other bulk interfaces *(skipping Audio `0x01`, HID `0x03`, and Mass Storage `0x08` unless `interface_number` is explicitly specified)*.

---

## OS Backend Matrix

| Target OS | `UsbBackend::Auto` | `UsbBackend::UsbPrint` | `UsbBackend::WinUsb` | `UsbBackend::Libusb` | `android_fd: Some(fd)` |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Windows** | `UsbPrint` -> `WinUsb` -> `Libusb` | Inbox `usbprint.sys` | Native `WinUSB` (`nusb`) | `rusb` *(feature `libusb`)* | — |
| **Linux** | Direct `usbfs` (`nusb`) | — | Direct `usbfs` (`nusb`) | `rusb` *(feature `libusb`)* | `usbfs` raw FD |
| **macOS** | `IOKit` (`nusb`) | — | `IOKit` (`nusb`) | `rusb` *(feature `libusb`)* | — |
| **Android** | Registered Android USB Host | — | — | — | `UsbDeviceConnection.getFileDescriptor()` |

---

## Exported API Summary

- **Connection & Config**: `open_usb(UsbEndpoint) -> Result<Channel>`, `UsbEndpoint::default_for(vid, pid)` (fields: `vid`, `pid`, `serial_number`, `interface_number`, `in_endpoint`, `out_endpoint`, `backend`, `android_fd`, `open_timeout`, `channel`), `UsbBackend` (`Auto = 0`, `UsbPrint = 1`, `WinUsb = 2`, `Libusb = 3`), `UsbDetail`.
- **Driver & Traits**: `UsbChannelDriver::open(&dyn UsbTransportBackend, UsbEndpoint)`, `UsbTransportBackend`, `UsbConnection`.
- **Discovery**: `devices(&dyn UsbTransportBackend, Option<DeviceFilter>)`, `discover(&dyn UsbTransportBackend, Option<DeviceFilter>)`, `UsbDeviceExt::to_endpoint`, `DeviceFilter`.
- **Backend Helpers (`allblue_usb::backend`)**: `select_endpoints`, `BulkEndpoints`, `UsbInterface`, `NativeUsbBackend`, `LibusbBackend`, `MockUsbBackend`, `WindowsAutoBackend` *(Windows)*, `WindowsUsbPrintDriver` *(Windows)*, `android_fd` *(Linux/Android)*.

---

## Usage Examples

### Driverless `open_usb` (`UsbBackend::Auto`) and Explicit Backend Pinning

```rust
use allblue_core::{Result, WriteMode};
use allblue_usb::{open_usb, UsbBackend, UsbEndpoint};
use std::time::Duration;

fn query_printer() -> Result<()> {
    // Probes UsbPrint -> WinUSB -> libusb on Windows; usbfs / IOKit on Linux / macOS
    let ch = open_usb(UsbEndpoint::default_for(0x0FE6, 0x811E))?;
    ch.clear_read_buffer();
    ch.write(b"\x10\x04\x01", WriteMode::Default)?;

    let mut status = [0u8; 1];
    ch.read_exact(&mut status, Duration::from_secs(2))?;
    ch.close()
}

fn open_explicit_interface() -> Result<allblue_core::Channel> {
    let mut ep = UsbEndpoint::default_for(0x1209, 0x0001);
    ep.backend = UsbBackend::WinUsb;
    ep.interface_number = Some(0);
    ep.in_endpoint = Some(0x81);
    ep.out_endpoint = Some(0x01);
    ep.serial_number = Some("SN-2026-01".into());
    open_usb(ep)
}
```

### Android USB Host (`UsbManager`)

Initialize `ALLBlueAndroidHost.initialize(context)` with the application or activity
and load `liballblue.so` from the application class loader (`System.loadLibrary("allblue")`).
The JVM and Flutter platform adapters do this during initialization. A native Android
app can package the Java host classes from `platforms/android` directly. A Rust
app embedding the USB crate in its own JNI library calls
`allblue_usb::backend::android_host::register(&env)` from its library's JNI_OnLoad.

Discovery lists attached devices before the Android grant. Keep the opaque ID returned
by discovery for the selected attachment. Re-enumerate after detach. The grant belongs
to that attachment, and the per-process ID can change after a restart. The Android host
rechecks the grant, opens the selected device and releases its source connection after
Rust duplicates its descriptor. An already authorized native consumer uses the ordinary
`ALLBlue::open(selected.to_endpoint()?)` path. Applications that already supply a
descriptor can continue to do so:

```rust
use allblue_core::Result;
use allblue_usb::{open_usb, UsbEndpoint};

fn open_from_android_usb_manager(vid: u16, pid: u16, granted_fd: i32) -> Result<allblue_core::Channel> {
    let mut ep = UsbEndpoint::default_for(vid, pid);
    ep.android_fd = Some(granted_fd);
    open_usb(ep)
}
```

### Android USB attachment events

Subscribe before refreshing the device list. Match rows by the discovery ID.
An attach supplies the Android device name and available interfaces, including
the interface number, alternate setting, class, subclass, protocol, and endpoint
count. A permission-granted event for that ID may add a serial. A detach removes
the row, invalidates the endpoint and ends its channel when the USB driver
observes removal. The next attachment at the same Android device path receives
a fresh ID. Close the watcher when the picker is disposed.

```dart
final events = ALLBlueUsb.watchHotplug().listen((event) {
  final info = event.device.detail as UsbDetail;
  updateUsbRow(event.device.id, event.kind, info.deviceName,
      info.interfaces, info.serialNumber);
});
try {
  final devices = await ALLBlue.devices(transport: Transport.usb);
  showUsbRows(devices);
  await pickerClosed;
} finally {
  await events.cancel();
}
```

Rust uses `allblue::usb::watch_hotplug()` and `next_timeout`. In C, release
each event device with `allblue_devices_free(device, 1)` and close the watcher
after the last read. A timeout yields an empty result. If the bounded native
queue overflows, refresh the device list after subscribing again.

### Live USB Hotplug Discovery

```rust
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn watch_usb_arrivals() -> allblue_core::Result<()> {
    use allblue_usb::{backend::NativeUsbBackend, discover, UsbDeviceExt};

    for dev in discover(&NativeUsbBackend, None)? {
        let _ep = dev.to_endpoint()?;
        break; // Dropping DeviceWatcher stops the background PnP / hotplug worker
    }
    Ok(())
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Selecting a discovered Windows device

Keep the entire discovered ID, including any interface component. For example, an
application can look up the user's selection and open that endpoint directly:

```rust
use allblue::{ALLBlue, ALLBlueDeviceExt, Error, ErrorCode, Result, Transport};

fn open_selected(id: &str) -> Result<allblue::Channel> {
    let selected = ALLBlue::devices(Transport::Usb, None)?.into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "Selected USB device is absent"))?;
    ALLBlue::open(selected.to_endpoint()?)
}
```

WinUSB exposes the uppercased PnP device instance ID. USBPrint exposes the
uppercased instance ID of the node that owns the USB printer interface.
A synthetic composite-interface example is
`USB\VID_1209&PID_0001&MI_01\7&AAA&0&0001`. Its parent can have an ID such as
`USB\VID_1209&PID_0001\5&AAA&0&1`. Auto uses a verified parent relationship to
deduplicate discovery rows. Reuse the selected row's own ID during open.
Serial numbers and VID/PID can be identical across multiple devices.

Auto passes the exact selector to each candidate. The optional libusb provider
enumerates bus/address IDs such as `usb:1:3` and cannot translate a PnP ID
into that address. An absent interface fails selection. A present interface can
also fail to open because of its driver or permissions. Rediscover after a
replug, port or driver change. Windows instance IDs and libusb addresses can
be reassigned, so neither proves the physical unit's identity across attachments.
Print queues and logical port names are outside the USB selector's namespace.
