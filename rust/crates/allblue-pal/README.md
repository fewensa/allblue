![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-pal

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)

> **ALLBlue Marine Codename — Deep-Sea Reef Foundation**: Auditable platform-abstraction primitives isolating OS handles, interruptible kernel waits, Objective-C autorelease scopes, and raw JNI vtables so upper crates remain `#![forbid(unsafe_code)]`.

`allblue-pal` is the internal platform interop crate shared by `allblue-ble`, `allblue-classic`, `allblue-usb`, `allblue-serial`, `allblue-hid`, and `allblue-ffi`.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| Unix `OwnedFd` / `BorrowedDeviceFd` / `WakePipe` / `poll` | ✅ | ✅ | ✅ | — | ✅ |
| Win32 `OwnedHandle` / `Win32OverlappedStream` / `CancelToken` | — | — | — | ✅ | — |
| Apple Objective-C `RetainedObjcPtr` & `AutoreleaseScope` | — | ✅ | ✅ | — | — |
| Native HID Collection Primitives *(`IOHIDManager` / `HidD` / `hidraw`)* | — | — | ✅ | ✅ | ✅ |
| BlueZ D-Bus Property Decoders *(`feature = "dbus"`)* | — | — | — | — | ✅ |
| Raw JNI Bridge Cache *(`JavaVmSlot` / `AttachGuard`)* | ✅ | — | ✅ | ✅ | ✅ |

---

## When to Depend on `allblue-pal`

- **Application developers** should depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue) for byte-stream hardware I/O or [`allblue-hid`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-hid) for discrete HID reports.
- **Transport driver authors** can depend on `allblue-pal` when building custom OS-level hardware drivers that require DMA-safe Win32 `OVERLAPPED` cancellation, interruptible Unix `poll` + `WakePipe` primitives, zero-bloat `jni-sys` method caching, or Apple `IOHIDManager` / `objc2` ownership helpers.

### Unsafe Code Firewall & Audit Rules

`allblue-pal` deliberately concentrates low-level FFI calls behind safe RAII Rust wrappers under strict workspace lints:
- `unsafe_op_in_unsafe_fn = "deny"`
- `clippy::undocumented_unsafe_blocks = "deny"` *(every `unsafe` block documents its exact `// SAFETY:` invariant)*
- `clippy::unwrap_used = "deny"` and `clippy::expect_used = "deny"`
- **Zero Tokio & Zero `jni-rs` Macro Bloat**: direct `jni-sys` vtable invocation keeps Android and desktop JNI libraries compact with minimal binary footprint.

---

## Installation & Cargo Features

```toml
[dependencies]
allblue-pal = "0.1"
```

| Feature / Target Dependency | Default | Scope | Description |
| :--- | :---: | :--- | :--- |
| `jni` | Auto on Android | Any target | Enables `allblue_pal::jni_ext` (`JavaVmSlot`, `AttachGuard`, `Env`, `jni-sys` re-export) on non-Android JVM hosts |
| `dbus` *(Linux optional dep)* | No | `target_os = "linux"` | Enables `allblue_pal::bluez` (`Property`, `Props`, `Interfaces`, `ManagedObjects`) for BlueZ D-Bus transports |

---

## Platform Module Topology

```mermaid
flowchart TD
    UPPER["Upper Crates<br/>allblue-{ble,classic,usb,serial,hid,ffi}"]
    PAL["allblue-pal (PalError)"]
    UNIX["unix (#[cfg(unix)])<br/>OwnedFd · BorrowedDeviceFd · WakePipe<br/>poll_fd_interruptible · linux hidraw"]
    WIN["windows (#[cfg(windows)])<br/>OwnedHandle · OverlappedEvent · CancelToken<br/>Win32OverlappedStream · DuplexNamedPipePair · hid"]
    APPLE["objc_ext & apple (#[cfg(target_vendor = 'apple')])<br/>RetainedObjcPtr · AutoreleaseScope · macOS iohid"]
    JNI["jni_ext (Android or feature = 'jni')<br/>JavaVmSlot · AttachGuard (PushLocalFrame/PopLocalFrame)"]
    BLUEZ["bluez (Linux + feature = 'dbus')<br/>ManagedObjects · Interfaces · Property"]

    UPPER --> PAL
    PAL --> UNIX & WIN & APPLE & JNI & BLUEZ
```

| Module | `cfg` Gate | Key Exported Types & Functions |
| :--- | :--- | :--- |
| *(root)* | Always | `PalError` (`os_code: Option<i32>`, `context: &'static str`, `PalError::new`, `PalError::from_io`) |
| `unix` | `#[cfg(unix)]` | `OwnedFd`, `BorrowedDeviceFd`, `set_nonblocking`, `WakePipe` (`new`, `read_fd`, `wake`, `drain`), `poll_fd_interruptible`, `PollOutcome` (`Ready`, `Woken`, `TimedOut`), plus `unix::hidraw` on Linux |
| `windows` | `#[cfg(windows)]` | `OwnedHandle`, `OverlappedEvent`, `CancelToken`, `Win32OverlappedStream`, `wait_overlapped_or_cancel`, `DuplexNamedPipePair`, `OverlappedNamedPipeServer`, `windows::hid` |
| `jni_ext` | `#[cfg(any(target_os = "android", feature = "jni"))]` | `JavaVmSlot` (`new`, `install`, `attach`), `AttachGuard` (`string_arg`, `bytes_arg`, `invoke`), `Env`, `Descriptor`, `Return`, `Reply`, `sys` (`jni_sys`) |
| `objc_ext` | `#[cfg(target_vendor = "apple")]` | `RetainedObjcPtr` (`objc2::rc::Retained`), `AutoreleaseScope::run` |
| `apple` | `#[cfg(target_os = "macos")]` | `devices`, `iohid` (`IOHIDManager` enumeration and report transport helpers) |
| `hid` | `#[cfg(any(windows, target_os = "macos"))]` | `Collection`, `Bus` (`Unknown`, `Usb`, `Bluetooth`, `BleHogp`) |
| `bluez` | `#[cfg(all(target_os = "linux", feature = "dbus"))]` | `Property`, `Props`, `Interfaces`, `ManagedObjects` |

---

## Usage Examples

### Interruptible Unix Descriptor Waiting (`WakePipe` + `poll_fd_interruptible`)

`WakePipe` pairs a non-blocking `O_CLOEXEC` pipe with `libc::poll` so reader threads sleep at 0% CPU and wake instantaneously on channel close without closing the device descriptor out from under an active syscall:

```rust
#[cfg(unix)]
fn wait_until_readable_or_cancelled(
    device_fd: std::os::fd::BorrowedFd<'_>,
    wake: &allblue_pal::unix::WakePipe,
) -> Result<bool, allblue_pal::PalError> {
    use allblue_pal::unix::{poll_fd_interruptible, PollOutcome};
    use std::time::{Duration, Instant};

    let deadline = Some(Instant::now() + Duration::from_secs(2));
    match poll_fd_interruptible(device_fd, wake.read_fd(), libc::POLLIN, deadline)? {
        PollOutcome::Ready(_revents) => Ok(true),
        PollOutcome::Woken | PollOutcome::TimedOut => Ok(false),
    }
}
```

### DMA-Safe Win32 Overlapped I/O (`Win32OverlappedStream` + `CancelToken`)

When a Win32 `ReadFile` or `WriteFile` times out or is cancelled via `CancelToken::cancel()`, `Win32OverlappedStream` issues `CancelIoEx` and blocks on `GetOverlappedResult(..., TRUE)` before returning — guaranteeing kernel DMA never writes into a stack buffer after the frame unwinds:

```rust
#[cfg(windows)]
fn overlapped_roundtrip(path: &str) -> Result<usize, allblue_pal::PalError> {
    use allblue_pal::windows::{CancelToken, Win32OverlappedStream};
    use std::time::Duration;

    let stream = Win32OverlappedStream::open(path, true, true)?;
    let cancel = CancelToken::new()?;

    stream.write(b"\x10\x04\x01", &cancel, Some(Duration::from_secs(1)))?;
    let mut reply = [0u8; 64];
    stream.read(&mut reply, &cancel, Some(Duration::from_secs(2)))
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
