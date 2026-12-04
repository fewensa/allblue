![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-serial

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)

> **ALLBlue Marine Codename — Electric Eel (Serial / UART & USB-Serial)**: Fires 8-bit clean (`0x00..=0xFF`) square-wave TX/RX pulses across native Win32 `COM` ports, POSIX TTYs, and rootless Android USB-UART bridges.

`allblue-serial` is the cross-platform Serial / UART transport crate for ALLBlue, unifying overlapped Win32 `COM` ports, raw POSIX `termios` TTYs (with custom non-standard baud rates), and userspace Android OTG USB-Serial chip drivers (`CDC-ACM`, `FTDI`, `CP210x`, `CH340`).

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Serial** *(UART / USB-Serial)* | ✅ | — | ✅ | ✅ | ✅ |

---

## When to Depend on `allblue-serial` Directly

- **Depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue)** for standard multi-transport discovery, `StdIoChannel`, and `AsyncChannel`. *(Note: `allblue::serial::SerialEndpoint::new(path, baud_rate)` accepts two arguments, whereas `allblue_serial::SerialEndpoint::new(path)` initializes `baud_rate` to `115_200` via `Default`.)*
- **Depend on `allblue-serial` directly** when building UART-only tools, driving custom `SerialBackend` / `MockSerialBackend` implementations, or embedding userspace `AndroidUsbSerialBackend` USB-UART drivers directly.

### Safety & Runtime Guarantees

- `config.rs`, `discovery.rs`, `driver.rs`, and `backend/usb_chips/*` enforce **`#![forbid(unsafe_code)]`**.
- Win32 `DCB` / `OVERLAPPED` and POSIX `termios` / `ioctl` wrappers enforce `unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- **Zero Tokio & Zero Cargo Feature Flags**: target-native backends compile automatically via `cfg` predicates.

---

## Installation

```toml
[dependencies]
allblue-serial = "0.2"
```

---

## OS & Userspace USB-UART Backends (`allblue_serial::backend`)

```mermaid
flowchart LR
    EP["SerialEndpoint<br/>path · baud_rate · 8N1<br/>flow_control · android_fd"]
    DRV["SerialChannelDriver::open()"]
    WIN["WindowsComBackend<br/>\\\\.\\COMx · FILE_FLAG_OVERLAPPED<br/>DCB + EscapeCommFunction"]
    UNIX["UnixTermiosBackend<br/>O_NONBLOCK + TIOCEXCL + cfmakeraw<br/>Linux BOTHER / macOS IOSSIOSPEED"]
    OTG["AndroidUsbSerialBackend<br/>Userspace usb_chips:<br/>CdcAcm · Ftdi · Cp210x · Ch340"]

    EP --> DRV
    DRV --> WIN
    DRV --> UNIX
    DRV --> OTG
```

| Target | Backend Type | Framing, Baud Rate & Discovery Details |
| :--- | :--- | :--- |
| **Windows** | `WindowsComBackend` | Normalizes `COM1..COM256` to `\\.\COMx`, opens exclusively (`dwShareMode = 0`) with `FILE_FLAG_OVERLAPPED`, configures `DCB` (5/6/7/8 data bits, parity, stop bits, RTS/CTS or XON/XOFF, standard & arbitrary baud rates), and resolves USB `vid`/`pid`/serial metadata |
| **Linux** | `UnixTermiosBackend` | Opens `O_RDWR \| O_NOCTTY \| O_NONBLOCK \| O_CLOEXEC` with `TIOCEXCL` lock, `cfmakeraw` 8-bit clean transparency, `termios2` `BOTHER` custom baud rates (e.g. `250000`, `921600`, `1500000`), `poll` + `WakePipe`, and `/sys/class/tty` + `inotify` discovery |
| **macOS** | `UnixTermiosBackend` | Enumerates `/dev/cu.*` callout nodes (avoiding `/dev/tty.*` carrier-detect stalls), applies `IOSSIOSPEED` custom baud rates, and monitors hotplug arrivals |
| **Android / Linux FD** | `AndroidUsbSerialBackend` | Drives `usb_chips::{CdcAcm, Ftdi, Cp210x, Ch340}` in userspace over a selected Android attachment or a granted `android_fd` — including automatic stripping of FTDI's 2-byte per-packet modem status header |
| **All Targets** | `MockSerialBackend` | Deterministic in-memory full-duplex UART pair and modem-line simulator |

---

## Exported API Summary

- **Endpoint & Framing**: `SerialEndpoint::new(path)` (default `115_200` baud, `DataBits::Eight`, `Parity::None`, `StopBits::One`, `SerialFlowControl::None`), `DataBits` (`Five = 5`, `Six`, `Seven`, `Eight`), `Parity` (`None`, `Odd`, `Even`), `StopBits` (`One = 1`, `Two`), `SerialFlowControl` (`None`, `RtsCts`, `XonXoff`), `SerialDetail`.
- **Driver & Modem Lines**: `SerialChannelDriver` (`open`, `set_dtr`, `set_rts`, `cts`, `dsr`, `dcd`, `ri`, `send_break`, `flush`), `OutputLine` (`Dtr`, `Rts`), `InputLine` (`Cts`, `Dsr`, `Dcd`, `Ri`), `SerialBackend`, `SerialPortIo` (alias `SerialConnection`).
- **Discovery**: `devices(Option<DeviceFilter>)`, `discover(Option<DeviceFilter>)`, `devices_with_backend`, `discover_with_backend`, `SerialDeviceExt::to_endpoint`, `DeviceFilter`.

---

## Usage Examples

### Opening a Desktop TTY / COM Port & Controlling `DTR` / `RTS`

```rust
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn talk_to_uart() -> allblue_core::Result<()> {
    use allblue_core::{DeviceDetail, WriteMode};
    use allblue_serial::{
        devices, DataBits, Parity, SerialChannelDriver, SerialDeviceExt, SerialEndpoint,
        SerialFlowControl, StopBits,
    };
    use std::{sync::Arc, time::Duration};

    // Filter attached FTDI (0x0403) USB-UART adapters
    let ports = devices(Some(Arc::new(|d| {
        matches!(&d.detail, DeviceDetail::Serial(s) if s.vid == Some(0x0403))
    })))?;

    let mut ep = match ports.first() {
        Some(dev) => dev.to_endpoint()?,
        None => SerialEndpoint::new(if cfg!(windows) { "COM3" } else { "/dev/ttyUSB0" }),
    };
    ep.baud_rate = 921_600;
    ep.data_bits = DataBits::Eight;
    ep.parity = Parity::None;
    ep.stop_bits = StopBits::One;
    ep.flow_control = SerialFlowControl::RtsCts;

    #[cfg(windows)]
    let backend = &allblue_serial::backend::WindowsComBackend;
    #[cfg(unix)]
    let backend = &allblue_serial::backend::UnixTermiosBackend;

    let ch = SerialChannelDriver::open(backend, ep)?;

    if let Some(serial) = ch.driver_as::<SerialChannelDriver>() {
        serial.set_dtr(true)?;
        serial.set_rts(true)?;
        let _cts = serial.cts()?;
    }

    ch.clear_read_buffer();
    ch.write(b"\x02PING\x03", WriteMode::Default)?;
    let mut ack = [0u8; 4];
    ch.read_exact(&mut ack, Duration::from_secs(2))?;
    ch.close()
}
```

### Rootless Android OTG USB-Serial (`CDC-ACM` / `FTDI` / `CP210x` / `CH340`)

Register the shared Android USB host before serial discovery. In an activity,
initialize `ALLBlueAndroidHost` with the application context and load the native
library through the application class loader. An app embedding its own JNI
library can call `android_usb_serial::register_host(&env)` during JNI_OnLoad.

The serial picker lists candidate CDC ACM data interfaces and recognized
FTDI, CP210x and CH340 interfaces before permission. Each returned serial path
belongs to one attachment, interface and alternate setting. Keep the whole
path from `device.to_endpoint()`. Re-enumerate after unplug or process restart.
Opening validates the bulk input/output endpoints on the selected interface.
Plain tty and PTY paths continue to use termios.

A Rust Android transport consumer preparing a selected port from its Connect
action can call the shared USB grant adapter on a worker thread:

```rust
#[cfg(target_os = "android")]
fn connect_selected(path: &str) -> allblue_core::Result<allblue_core::Channel> {
    use allblue_core::{Error, ErrorCode};
    use allblue_serial::{backend::{android_usb_serial, AndroidUsbSerialBackend},
        devices, SerialChannelDriver, SerialDeviceExt};
    use std::time::Duration;

    let selected = devices(None)?.into_iter().find(|row| row.id == path)
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "Selected adapter is absent"))?;
    let endpoint = selected.to_endpoint()?;
    android_usb_serial::access(&endpoint, true, Duration::from_secs(30))?;
    SerialChannelDriver::open(&AndroidUsbSerialBackend, endpoint)
}
```

With a prepared attachment, a passive check uses `interactive = false` and an
ordinary open rechecks the grant. For an existing caller-supplied USB Host FD:

```rust
#[cfg(any(target_os = "linux", target_os = "android"))]
fn open_android_usb_serial(
    granted_fd: i32,
    vid: u16,
    pid: u16,
) -> allblue_core::Result<allblue_core::Channel> {
    use allblue_serial::{
        backend::AndroidUsbSerialBackend, SerialChannelDriver, SerialEndpoint,
    };

    let mut ep = SerialEndpoint::default();
    ep.baud_rate = 115_200;
    ep.android_fd = Some(granted_fd);
    ep.vid = Some(vid);
    ep.pid = Some(pid);

    SerialChannelDriver::open(&AndroidUsbSerialBackend, ep)
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

On a Unix termios port, write reports count the bytes accepted by the operating
system. A full-payload submission callback runs once after the final write
system call accepts its bytes. Cancellation interrupts a pending readiness wait
and preserves the accepted prefix. A new write on the same live port can
proceed. A serial port supplies no acknowledgement from a remote application.

The default inbound ring retains the latest bytes. An explicit blocking ring
keeps bounded recent history while the watcher is the only consumer. Once a
pull reader starts, it participates in backpressure. Clearing the read buffer
leaves watcher queues intact.
