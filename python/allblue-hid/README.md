![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-hid

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Python 3.9+](https://img.shields.io/badge/Python-3.9%2B%20%7C%20PyPy-3776ab.svg)](https://pypi.org/project/allblue-hid/)
[![Typed: PEP 561](https://img.shields.io/badge/Typing-PEP%20561%20Strict-0a7ea4.svg)](https://github.com/fewensa/allblue/tree/main/python/allblue-hid)

> **ALLBlue Marine Codename — Anglerfish (Python Standalone HID)**: Discrete `[report_id + payload]` USB, Bluetooth Classic, and BLE HOGP HID report I/O for Python `3.9+` with zero dependency on `allblue`.

`allblue-hid` is the standalone Human Interface Device (HID) report SDK in the **ALLBlue** ecosystem. Unlike byte-stream transports (BLE UART, SPP, USB Bulk, Serial), HID hardware exchanges discrete, framed `Output`, `Input`, and `Feature` packets where packet boundaries and explicit report IDs (`0x00..0xFF`) are part of the protocol contract. `allblue-hid` ships as an independent `cffi` ABI package over a compact zero-Tokio native library with 7-platform prebuilt wheels.

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: |
| **HID** *(Discrete HID reports)* | ✅ | ✅ | ✅ |

---

## Why a Standalone Anglerfish Package?

| Characteristic | `allblue-hid` (Anglerfish · Discrete HID) | [`allblue`](https://pypi.org/project/allblue/) (Transport channels) |
| :--- | :--- | :--- |
| **Framing Model** | Exact report boundaries with explicit `report_id: int` (`0x00..0xFF`) | Continuous byte stream (`read`, `read_exact`, `WriteMode`) |
| **Report Channels** | `write_output_report`, `read_input_report`, `send_feature_report`, `get_feature_report` | Bidirectional TX/RX stream with pluggable flow control |
| **Runtime Footprint** | Links only `liballblue_hid` (zero `allblue` dependency) | Links `liballblue` (BLE, Classic, USB, Serial) |
| **Typical Hardware** | Barcode scanners, FIDO/security keys, POS peripherals, LED/sensor controllers | Thermal/label printers, scales, industrial UART & GATT bridges |

---

## Installation

```sh
pip install allblue-hid
# or with uv
uv add allblue-hid
```

### Prebuilt Wheel Matrix (`py3-none-<platform>`)

Every wheel bundles `liballblue_hid` and works across CPython `3.9`–`3.14+` and PyPy without a C/Rust toolchain:

| OS | Wheel Platform Tags | Native OS HID Stack |
| :--- | :--- | :--- |
| **Linux** (`glibc >= 2.17`) | `manylinux2014_x86_64`, `manylinux2014_aarch64`, `manylinux2014_armv7l` | Linux `hidraw` / `uhid` (USB & Bluetooth HID) |
| **macOS** (`11.0+`) | `macosx_11_0_universal2` (`arm64` + `x86_64`) | `IOHIDManager` |
| **Windows** | `win_amd64`, `win_arm64`, `win32` | Win32 `HidD_*` + overlapped report I/O (USB, BT, BLE HOGP) |

---

## Architecture & Dual-Queue Report Isolation

Inbound HID `Input` reports are fanned out in native code so `watch_input_reports()` subscribers (`HidReportWatcher`) and synchronous `read_input_report()` callers never steal packets from one another, and `clear_read_buffer()` flushes only the pull queue:

```text
USB / Bluetooth / BLE HOGP HID Device
  |
  +-- Input Reports ---> [ Native Report Tee ]
  |                            |
  |                            +--> HidReportWatcher: dev.watch_input_reports()
  |                            |      Yields (report_id, bytes) via sync `for` or `async for`
  |                            |
  |                            +--> Pull Report Queue: dev.read_input_report(max_length, timeout)
  |                                   dev.clear_read_buffer() drains pull queue only
  |
  +-- Output Reports <-- dev.write_output_report(report_id, payload) -> bytes_written
  |
  +-- Feature Reports <> dev.send_feature_report(report_id, payload) / dev.get_feature_report(report_id, max_length)
```

---

## Quick Start

### Synchronous Report I/O (`ALLBlueHidDevice`)

```python
from allblue_hid import ALLBlueHidDevice

# 1. Snapshot connected HID interfaces matching vendor ID and vendor-defined usage page
devices = ALLBlueHidDevice.devices(
    filter=lambda info: info.vid == 0x05E0 and info.usage_page == 0xFF00
)

# 2. Open the device and exchange Feature, Output, and Input reports
with ALLBlueHidDevice.open(devices[0]) as dev:
    dev.clear_read_buffer()

    # Feature report (configuration / calibration)
    dev.send_feature_report(0x02, b"\x01\x05\x00\x00")
    feature_cfg = dev.get_feature_report(0x02, max_length=64)

    # Zero-copy Output report accepts bytes, bytearray, or memoryview
    written = dev.write_output_report(0x01, memoryview(b"\xa0\x01\x00"))

    # Pull one Input report (report_id=0 for unnumbered descriptors)
    report_id, payload = dev.read_input_report(max_length=64, timeout=2.0)
```

### Live Hotplug Discovery & `asyncio` Report Streaming

Both `HidDeviceWatcher` (returned by `ALLBlueHidDevice.discover()`) and `HidReportWatcher` (returned by `dev.watch_input_reports()`) implement synchronous `with` / `for` **and** asynchronous `async with` / `async for`:

```python
import asyncio
from allblue_hid import ALLBlueHidDevice


async def stream_scanner_reports() -> None:
    # Wait for a matching HID scanner to be attached; exiting `async with` stops OS hotplug monitoring
    async with ALLBlueHidDevice.discover(
        filter=lambda info: info.vid == 0x05E0 and info.pid == 0x1200
    ) as hotplug:
        async for target_info in hotplug:
            break

    with ALLBlueHidDevice.open(target_info) as dev:
        async with dev.watch_input_reports() as reports:
            async for report_id, data in reports:
                print(f"Input report 0x{report_id:02x}: {data.hex()}")
                break


# asyncio.run(stream_scanner_reports())
```

---

## API Reference

### Exported Symbols (`allblue_hid`)

```python
from allblue_hid import (
    ALLBlueHidDevice,
    ALLBlueHidInfo,
    HidDeviceWatcher,
    HidReportWatcher,
)
```

### `ALLBlueHidInfo` Fields

`ALLBlueHidInfo` is a frozen `@dataclass` describing an enumerated HID interface:

- **Identity & Routing**: `id: str`, `path: str`, `bus_type: int` (`0` = Unknown, `1` = USB, `2` = Bluetooth, `3` = BLE HOGP)
- **USB / HID Descriptors**: `vid: int`, `pid: int`, `release_number: int`, `usage_page: int`, `usage: int`
- **Metadata Strings**: `serial_number: str | None`, `manufacturer: str | None`, `product: str | None`
- **Report Lengths**: `max_input_report_len: int`, `max_output_report_len: int`, `max_feature_report_len: int`

### `ALLBlueHidDevice` Methods

| Method | Signature | Behavior |
| :--- | :--- | :--- |
| `devices` | `(filter: Callable[[ALLBlueHidInfo], bool] \| None = None) -> list[ALLBlueHidInfo]` | Returns an immediate snapshot of attached HID interfaces. |
| `discover` | `(filter: Callable[[ALLBlueHidInfo], bool] \| None = None) -> HidDeviceWatcher` | Starts live HID hotplug monitoring (`with` / `async with`, `for` / `async for`). |
| `open` | `(info: ALLBlueHidInfo) -> ALLBlueHidDevice` | Opens `info.id` (falling back to `info.path`); supports `with ... as dev:`. |
| `write_output_report` | `(report_id: int, payload: bytes \| bytearray \| memoryview) -> int` | Sends an Output report with explicit `report_id` and returns bytes written. |
| `write_report` / `write_report_async` | `(report_id, payload, on_submitted=None)` | Returns `HidWriteReport` with confirmation, confirmed payload bytes, uncertain bytes, unsent bytes and any operational error. |
| `cancel_writes` | `() -> None` | Cuts off output reports already admitted. Input and feature reports stay available. |
| `read_input_report` | `(max_length: int = 64, timeout: float \| None = 2.0) -> tuple[int, bytes]` | Reads `(report_id, payload)`. `timeout=0` polls; `timeout=None` blocks indefinitely. |
| `clear_read_buffer` | `() -> None` | Clears buffered Input reports in the pull queue without affecting `watch_input_reports()`. |
| `send_feature_report` | `(report_id: int, payload: bytes \| bytearray \| memoryview) -> None` | Sends a HID Feature report (`SET_REPORT`). |
| `get_feature_report` | `(report_id: int, max_length: int = 64) -> bytes` | Fetches a HID Feature report (`GET_REPORT`) for `report_id`. |
| `watch_input_reports` | `() -> HidReportWatcher` | Subscribes to `(report_id, bytes)` tuples (`for` and `async for`). |
| `close` | `() -> None` | Idempotently closes active report watchers and releases the OS HID handle. |

### Error Mapping

`allblue-hid` translates native HID status codes directly into standard Python built-in exceptions:

| Native Failure | Python Exception Raised |
| :--- | :--- |
| Invalid argument / oversized report (`-1`, `-6`) | `ValueError` |
| Device not found (`-2`) | `FileNotFoundError` |
| Insufficient OS permissions / `hidraw` access (`-3`) | `PermissionError` |
| Input report read timeout (`-4`) | `TimeoutError` |
| Device disconnected or already closed (`-5`) | `ConnectionError` |
| Unsupported feature operation (`-7`) | `NotImplementedError` |
| Device busy (`-8`) | `BlockingIOError` |
| OS I/O or internal error (`-9`, `-10`) | `OSError` |

---

## Native Library Resolution (Source Builds & Offline Environments)

Prebuilt wheels load their bundled `_libs/` shared library directly. When installing from `sdist` or running inside an ALLBlue checkout, `allblue-hid` honors the standard resolver variables:

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Loads `liballblue_hid.so`/`.dylib` or `allblue_hid.dll` (or `*_ffi`) from this directory. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds `allblue-hid-ffi` locally via Cargo (`--profile release-ffi`, `CARGO_BUILD_JOBS=4`). |
| `ALLBLUE_CACHE_DIR` | Overrides the verified SHA-256 cache directory. |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download` for corporate mirrors. |
| `ALLBLUE_OFFLINE=1` | Forbids network downloads when resolving `sdist` native binaries. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Standalone HID open retry

Pass `retry=OpenRetry(max_attempts=2, delay=0.1, timeout=2.0)` to
`ALLBlueHidDevice.open(info)` or `await ALLBlueHidDevice.open_async(info)`.
The durations are in seconds. Omitting retry uses one attempt. Cancelling an
async open cancels native acquisition and closes a handle that arrives late.
On Android, the corresponding `open_android_fd` methods borrow a descriptor
from the device already authorized by the host.

### HID discovery activity

Read the current state and subsequent changes from a context-managed watcher. It supports both synchronous and asynchronous iteration.

```python
with ALLBlueHidDevice.watch_discovery_state() as states:
    print(next(states))

async with ALLBlueHidDevice.watch_discovery_state() as states:
    print(await anext(states))
```
