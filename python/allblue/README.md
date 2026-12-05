![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Python 3.9+](https://img.shields.io/badge/Python-3.9%2B%20%7C%20PyPy-3776ab.svg)](https://pypi.org/project/allblue/)
[![Typed: PEP 561](https://img.shields.io/badge/Typing-PEP%20561%20Strict-0a7ea4.svg)](https://github.com/fewensa/allblue/tree/main/python/allblue)

> **ALLBlue Marine Codename — The Legendary Sea (Python Sync & `asyncio`)**: BLE, Bluetooth Classic, USB, Serial, and TCP/UDP unified in one typed Python `3.9+` interface with 7-platform ABI wheels.

`allblue` is the official Python byte-stream SDK for **ALLBlue**. Built on ABI-mode `cffi` (`py3-none-<platform>` wheels compatible across CPython `3.9`–`3.14+` and PyPy without recompilation) over a compact zero-Tokio native library, it pairs synchronous `with` context managers and `asyncio` (`open_async`) with zero-copy `memoryview` writes and non-stealing Broadcast-Tee watchers.

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion.

## Bounded open

```python
retry = allblue.OpenRetry(max_attempts=2, delay=0.3, timeout=8)
with allblue.open(endpoint, retry=retry) as channel:
    channel.write(payload)

async with await allblue.open_async(endpoint, retry=retry) as channel:
    await channel.write(payload)
```

Durations are seconds. The timeout covers preparation and retry waits. Pass `interactive=True` to allow a user-driven access request.

## Discovery activity

```python
with allblue.watch_discovery_state(allblue.Transport.NET) as states:
    for active in states:
        show_discovering(active)

# In an async task
async with allblue.watch_discovery_state(allblue.Transport.NET) as states:
    async for active in states:
        show_discovering(active)
```

The first value is the current state. Exit the context to close the watcher. Call `allblue.is_discovering()` for an aggregate snapshot.

## Network channels and discovery

Use `with open_tcp(TcpEndpoint(host, port)) as channel` or
`with open_udp(UdpEndpoint(host, port)) as channel` with a caller-supplied address.
The async equivalents are `async_open_tcp` and `async_open_udp`.
Iterate `discover_net(options)` in a `with` block, or use
`async with await async_discover_net(options) as devices` and `async for`.
`NetDiscoveryOptions` accepts UDP probes, mDNS service types, and TCP candidates.
`device.to_endpoint()` carries the discovered binding into the next connection.

`WifiHotspot` and `AsyncWifiHotspot` provide `scan_access_points`, `current_network`,
and `connect`. Use the session as a context manager and read its `info.gateway_ip`
and `info.bind` to open a socket on the associated network.

---

## Marine Codenames

`allblue` connects five transports behind protocol-specific endpoint dataclasses on `open(endpoint)`, followed by one identical `Channel` / `AsyncChannel`:

| Marine Codename | Hardware Bus | Endpoint Dataclass | Physical & Protocol Highlights |
| :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | `BleEndpoint` | Dynamic MTU chunking, `IVT_FF03` credit flow control, and custom `CustomFlowConfig` parsers |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | `ClassicEndpoint` | Sustained RFCOMM / SPP byte streams and Apple MFi `ExternalAccessory` sessions |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | `UsbEndpoint` | Driverless Windows `USBPRINT` / `WINUSB` probing, macOS `IOKit`, Linux `usbfs`, and `LIBUSB` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | `SerialEndpoint` | 8-bit clean POSIX `termios` and Win32 overlapped COM I/O with `RTS_CTS` / `XON_XOFF` flow control |
| **Dolphin** | **Net** | `TcpEndpoint` / `UdpEndpoint` | Raw TCP/UDP and parameterized UDP/mDNS discovery |
| **Anglerfish** *(Sibling)* | **HID** *(Discrete Reports)* | [`allblue-hid`](https://pypi.org/project/allblue-hid/) | Standalone sibling PyPI package (`ALLBlueHidDevice`) for framed `Output`, `Input`, and `Feature` reports |

---

## Use an existing connection

Implement `CustomDriver.attach(sink)` and `detach(sink)` for each attachment. Forward incoming packets to `sink.push_data(data)` and a terminal cause to `sink.disconnect(kind)`. Supply `max_packet_size` and `write_packet(data, control)`. The driver returns a confirmed byte count, or a `DriverWriteResult` with the confirmed prefix, error status and delivery uncertainty. Drivers that observe host submission set `observes_submission` and call `control.submitted()` at that boundary. A blocking packet writer can check `control.cancelled` while it waits.

```python
from allblue import ALLBlue, CustomEndpoint

with ALLBlue.open(CustomEndpoint(driver=existing_driver)) as channel:
    report = channel.write_report(command)
    print(report.confirmed_bytes, report.confirmation)
```

The default ownership is borrowed. Closing the channel detaches that sink. Set `ownership=DriverOwnership.TRANSFERRED` to close the external driver once, including after a partially failed attachment. Ownership starts when `attach` begins. Each open attaches the existing driver once, including when a retry policy allows more attempts. Set `framing=DriverFraming.DATAGRAM` on a message-oriented driver to preserve whole datagrams. Supply a `CustomGatt` provider through the driver's `gatt` attribute to open a `BleChannel` with profile, read and MTU operations. The async entry point returns the corresponding async channel.

## Installation

```sh
pip install allblue
# or with uv
uv add allblue
```

For discrete USB/Bluetooth HID report devices (`[report_id + payload]`), install the standalone [`allblue-hid`](https://pypi.org/project/allblue-hid/) package alongside or independently of `allblue`.

### Prebuilt Wheel Matrix (`py3-none-<platform>`)

Every wheel bundles a stripped, zero-Tokio native `liballblue` shared library and works across all supported Python 3 minor versions:

| OS | Architecture | Wheel Platform Tag | Native Backends |
| :--- | :--- | :--- | :--- |
| **Linux** (`glibc >= 2.17`) | `x86_64`, `aarch64`, `armv7l` | `manylinux2014_{x86_64,aarch64,armv7l}` | BlueZ D-Bus (BLE), BlueZ RFCOMM, `usbfs` / `libusb`, `termios` |
| **macOS** (`11.0+`) | Universal (`arm64` + `x86_64`) | `macosx_11_0_universal2` | CoreBluetooth, IOBluetooth / MFi EA, IOKit / `libusb`, `termios` |
| **Windows** | `x64`, `ARM64`, `x86` | `win_amd64`, `win_arm64`, `win32` | WinRT BLE, Winsock RFCOMM, `usbprint.sys` + WinUSB + `libusb`, Win32 COM |

---

## Architecture & Broadcast-Tee Data Flow

Inbound bytes arriving from hardware are split inside the native core before crossing into Python. Push iterators (`ch.watch()`) and pull readers (`ch.read()` / `ch.read_exact()`) operate on independent queues and never steal bytes from each other:

```text
Hardware Endpoint (BLE | Classic | USB | Serial | Net)
  |
  +-- Inbound RX --> [ Native Broadcast-Tee ]
  |                        |
  |                        +--> Track A: ch.watch() for bytes / ch.watch_packets() for packet boundaries
  |                        |      Dual sync `for` & async `async for` Watcher (256-slot inbox)
  |                        |
  |                        +--> Track B: ch.read() / ch.read_exact() / ch.try_read()
  |                               ch.clear_read_buffer() flushes Track B without touching Track A
  |
  +-- Outbound TX <- [ WriteMode Framing Engine ]
                       DEFAULT (0) | SINGLE_PACKET (1) | CHUNKED (2) | IVT_FF03 (3) | CUSTOM_FLOW (1000)
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. If an older native library lacks the query, the SDK returns an empty set.

```python
from allblue import Transport, supported_transports, supports_transport

available = supported_transports()
show_usb = supports_transport(Transport.USB)
```

## Quick Start

### Synchronous Context Manager (`allblue.open`)

```python
import allblue
from allblue import Transport, UsbDetail, UsbEndpoint, WriteMode

# 1. Enumerate attached USB hardware with a typed Python predicate
printers = allblue.devices(
    Transport.USB,
    filter=lambda d: isinstance(d.detail, UsbDetail) and d.detail.vid == 0x0FE6,
)

# 2. Open directly from a discovered device (or construct UsbEndpoint(vid=0x0FE6, pid=0x811E))
with allblue.open(printers[0].to_endpoint()) as ch:
    ch.clear_read_buffer()
    # Zero-copy write accepts bytes, bytearray, or memoryview
    ch.write(b"\x10\x04\x01", mode=WriteMode.DEFAULT)
    status = ch.read_exact(1, timeout=2.0)
```

### `asyncio` Discovery, `open_async`, and Dual-Mode `Watcher`

Both `allblue.discover()` (`DeviceWatcher`) and `ch.watch()` (`Watcher`) implement `__iter__` **and** `__aiter__` plus `with` **and** `async with`. Breaking out of the loop or exiting the context block immediately stops the underlying OS scan or unregisters the native callback:

```python
import asyncio
import allblue
from allblue import BleEndpoint, BleProfile, Transport, WriteMode


async def print_over_ble(payload: memoryview) -> bytes:
    # Live BLE scan — stops automatically as soon as the `async with` block exits
    async with allblue.discover(
        Transport.BLE,
        filter=lambda d: d.name is not None and d.name.startswith("PRT-"),
    ) as scanner:
        async for device in scanner:
            target_id = device.id
            break

    endpoint = BleEndpoint(
        device_id=target_id,
        profile=BleProfile.IVT_FF00,
        write_mode=WriteMode.IVT_FF03,
    )
    async with await allblue.open_async(endpoint) as ch:
        async with ch.watch() as wiretap:
            ch.clear_read_buffer()
            await ch.write(payload, mode=WriteMode.IVT_FF03)
            ack = await ch.read_exact(4, timeout=3.0)
            # Track A still holds its independent copy of the inbound frame
            first_observed = await wiretap.__anext__()
            assert len(first_observed) >= 1
            return ack


# asyncio.run(print_over_ble(memoryview(b"\x1b\x40Hello\n")))
```

---

## Endpoint Configuration by Transport

```python
from allblue import (
    BleEndpoint,
    BleProfile,
    ClassicEndpoint,
    CustomFlowConfig,
    FlowDecision,
    SerialEndpoint,
    SerialFlowControl,
    SerialParity,
    UsbBackend,
    UsbEndpoint,
    WriteMode,
    WriteWithResponse,
)

# 1. BLE with custom GATT UUIDs and user-defined credit/MTU flow control
def parse_flow(packet: bytes) -> FlowDecision:
    if len(packet) >= 4 and packet[0] == 0xA5:
        return FlowDecision(
            credit_delta=packet[1],
            new_mtu=int.from_bytes(packet[2:4], "little"),
        )
    return FlowDecision()

ble_ep = BleEndpoint(
    device_id="AA:BB:CC:DD:EE:FF",
    profile=BleProfile.CUSTOM,
    service_uuid="6e400001-b5a3-f393-e0a9-e50e24dcca9e",
    write_uuid="6e400002-b5a3-f393-e0a9-e50e24dcca9e",
    notify_uuid="6e400003-b5a3-f393-e0a9-e50e24dcca9e",
    flow_uuid="6e400004-b5a3-f393-e0a9-e50e24dcca9e",
    write_with_response=WriteWithResponse.WITHOUT_RESPONSE,
    write_mode=WriteMode.CUSTOM_FLOW,
    custom_flow=CustomFlowConfig(parse_packet=parse_flow, initial_credits=4, initial_mtu=180),
    connect_timeout=5.0,
)

# 2. Bluetooth Classic (SPP RFCOMM or Apple MFi ExternalAccessory)
spp_ep = ClassicEndpoint(
    device_id="AA:BB:CC:DD:EE:FF",
    spp_uuid="00001101-0000-1000-8000-00805f9b34fb",
    secure=True,
)
mfi_ep = ClassicEndpoint(device_id="EA-ACC-001", mfi_protocol="com.vendor.datapath")

# 3. USB (AUTO, USBPRINT, WINUSB, or LIBUSB)
usb_ep = UsbEndpoint(
    vid=0x0FE6,
    pid=0x811E,
    serial_number="PRT-2026-0001",
    backend=UsbBackend.AUTO,
)

# 4. Serial / UART (8N1 with hardware RTS/CTS flow control)
serial_ep = SerialEndpoint(
    path="/dev/ttyUSB0",
    baud_rate=115200,
    data_bits=8,
    parity=SerialParity.NONE,
    stop_bits=1,
    flow_control=SerialFlowControl.RTS_CTS,
)
```

---

## API Reference Overview

### Module Entrypoints (`allblue` / `ALLBlue`)

| Function | Signature | Description |
| :--- | :--- | :--- |
| `open` | `(endpoint: Endpoint) -> Channel` | Opens a synchronous channel (`with allblue.open(ep) as ch:`). |
| `open_async` | `async (endpoint: Endpoint) -> AsyncChannel` | Opens an `asyncio` channel (`async with await allblue.open_async(ep) as ch:`). |
| `devices` | `(transport: Transport = Transport.ALL, filter: Callable[[ALLBlueDevice], bool] \| None = None) -> list[ALLBlueDevice]` | Immediate snapshot of attached/paired devices; `ALLBlueDevice.to_endpoint()` builds a ready `Endpoint`. |
| `discover` | `(transport: Transport = Transport.ALL, filter: Callable[[ALLBlueDevice], bool] \| None = None) -> DeviceWatcher` | Live scan / hotplug watcher supporting both sync `for` and `async for`. |

### `Channel` & `AsyncChannel` Contract

`ALLBlueChannel` and `AsyncALLBlueChannel` are exported as aliases for `Channel` and `AsyncChannel`.

| Member | `Channel` (Sync) | `AsyncChannel` (`asyncio`) | Semantics |
| :--- | :--- | :--- | :--- |
| `state` | `ConnectionState` | `ConnectionState` | `CONNECTING`, `CONNECTED`, `DISCONNECTING`, or `DISCONNECTED`. |
| `max_packet_size` | `int` | `int` | Negotiated single-packet payload limit in bytes. |
| `write` | `(data: Buffer, mode=WriteMode.DEFAULT) -> None` | `async (data: Buffer, mode=WriteMode.DEFAULT) -> None` | Zero-copy send over `bytes \| bytearray \| memoryview`. |
| `read` | `(max_bytes: int, timeout: float \| None = 2.0) -> bytes` | `async (max_bytes: int, timeout: float \| None = 2.0) -> bytes` | Reads up to `max_bytes` (`timeout=None` waits indefinitely). |
| `read_exact` | `(length: int, timeout: float = 2.0) -> bytes` | `async (length: int, timeout: float = 2.0) -> bytes` | Reads exact `length` bytes or raises `TimeoutError`. |
| `try_read` | `(max_bytes: int = 4096) -> bytes` | `(max_bytes: int = 4096) -> bytes` | Non-blocking drain of buffered Track B bytes (`b""` if empty). |
| `clear_read_buffer` | `() -> None` | `() -> None` | Clears Track B pull buffer without affecting `watch()`. |
| `watch` | `() -> Watcher` | `() -> Watcher` | Track A Broadcast-Tee subscription (`for` & `async for` over `bytes`). |
| `watch_state` | `() -> StateWatcher` | `() -> StateWatcher` | Connection state subscription (`for` & `async for` over `ConnectionState`). |
| `set_custom_flow` | `(flow: CustomFlowConfig \| None) -> None` | `(flow: CustomFlowConfig \| None) -> None` | Installs, replaces, or clears (`None`) a runtime flow-control parser. |
| `close` | `() -> None` | `async () -> None` | Idempotent close; unregisters active watchers and wakes blocked readers. |

### Exception Hierarchy

Every error subclasses both `ALLBlueError` and the matching Python built-in exception so `except TimeoutError:` or `except ALLBlueError:` both work naturally:

| Status Code | Exception (`ALLBlue*` Alias) | Python Built-in Base |
| :--- | :--- | :--- |
| `INVALID_ARG (-1)` | `InvalidArgError` (`ALLBlueInvalidArgError`) | `ValueError` |
| `NOT_FOUND (-2)` | `NotFoundError` (`ALLBlueNotFoundError`) | `FileNotFoundError` |
| `PERMISSION (-3)` | `PermissionError` (`ALLBluePermissionError`) | `builtins.PermissionError` |
| `TIMEOUT (-4)` | `TimeoutError` (`ALLBlueTimeoutError`) | `builtins.TimeoutError` |
| `DISCONNECTED (-5)` | `DisconnectedError` (`ALLBlueDisconnectedError`) | `ConnectionError` |
| `PACKET_TOO_BIG (-6)` | `PacketTooBigError` (`ALLBluePacketTooBigError`) | `ValueError` |
| `UNSUPPORTED (-7)` | `UnsupportedError` (`ALLBlueUnsupportedError`) | `NotImplementedError` |
| `BUSY (-8)` | `BusyError` (`ALLBlueBusyError`) | `BlockingIOError` |
| `IO (-9)` | `IoError` (`ALLBlueIOError`) | `OSError` |
| `INTERNAL (-10)` | `InternalError` (`ALLBlueInternalError`) | `RuntimeError` |

---

## Native Library Resolution (Source Builds & Offline Environments)

Platform wheels use their bundled `_libs/` shared library automatically. When running from a source distribution (`sdist`) or repository checkout, `allblue` resolves `liballblue` in strict priority order:

| Environment Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Loads `liballblue.so`/`.dylib` or `allblue.dll` (or `*_ffi` build output) directly from this directory. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Compiles `allblue-ffi` locally via Cargo (`--profile release-ffi`, `CARGO_BUILD_JOBS=4`) from a repo checkout. |
| `ALLBLUE_CACHE_DIR` | Overrides the SHA-256 verified archive cache path (`~/.cache/allblue`, `~/Library/Caches/allblue`, or `%LOCALAPPDATA%\allblue\cache`). |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download` when fetching pinned release archives. |
| `ALLBLUE_OFFLINE=1` | Disables network downloads; requires a bundled wheel library, `ALLBLUE_LIB_DIR`, source build, or verified cache hit. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

Use `info = tcp.net_info()` on either a sync or async channel to inspect its
observed TCP endpoints, including `info.local_port` for an ephemeral source
port. UDP returns `None`. Read the snapshot before closing the channel; the
immutable result remains usable afterwards.

## BLE advertisements, GATT and write limits

`allblue.ble.adapter_state()` reads adapter state passively. An asynchronous snapshot is available as `adapter_state_async()`. Use `watch_adapter_state()` with a `with` or `async with` block to receive the initial state and subsequent changes. Both `devices()` and `discover()` copy the advertised local name, observed address, signed TX power, service data, and ordered manufacturer records while the native device is live. Open by the selected device ID, which can differ from its address.

```python
from dataclasses import replace
import allblue

selected, *_ = allblue.devices(allblue.Transport.BLE)
endpoint = replace(selected.to_endpoint(), profile_candidates=(
    allblue.BleProfileCandidate(allblue.BleUuidMatch.prefix("0000fff0"),
                                allblue.BleUuidMatch.exact("fff1")),
), inter_chunk_delay=0.008, preferred_mtu=247, write_stall_timeout=3)
with allblue.open(endpoint) as channel:
    profile = channel.profile_info()
    status = channel.read_characteristic("2a19", service_uuid="180f", timeout=2)
    limits = channel.mtu()
    channel.write(b"hello")
```

Python durations are seconds. `mtu()` keeps the ATT MTU, platform payload limit, IVT peer announcement, and effective chunk size separate. An unavailable observation is `None`. `watch_mtu()` raises `UnsupportedError` on backends without reliable observation. An IVT stall raises `TimeoutError` by default. Set `ivt_fallback_on_credit_timeout=True` to send the remaining suffix in chunked mode. `await allblue.open_async(endpoint)` returns the async BLE channel with the same capabilities.

On Linux, this command runs the public Python BLE tests against the private BlueZ fixture, including the peer's recorded FF02 payloads. Build the production FFI library first. Set `PYTHONPATH=python/allblue/src` and `ALLBLUE_LIB_DIR=$PWD/rust/target/debug`.

```sh
cargo build --manifest-path rust/Cargo.toml -p allblue-ffi
cargo run --manifest-path rust/Cargo.toml -p allblue-hwsim --example ble_sdk_fixture -- python -m pytest -q python/allblue/tests/test_ble.py
```

Read `channel.disconnect_reason` after the disconnected state to get its stable
`kind` and optional native diagnostic, including after `close()`.

```python
async with await allblue.open_async(endpoint) as channel:
    pending = channel.write_report(command, on_submitted=mark_submitted)
    # A UI action can now await channel.cancel_writes().
    report = await pending
    print(report.outcome, report.confirmed_bytes, report.unsubmitted_bytes)
```

The async channel admits the write when the method is called. Await or schedule
the returned coroutine to execute it. The optional callback runs on the writing
thread when the backend observes full submission. The report names the actual
confirmation level. `submitted_unknown_bytes` is `None` if its count is
unknown. Synchronous channels expose the same methods without `await`.

### Interface-bound UDP discovery

For printer discovery, select a specific IPv4 address and supply the device
protocol's query, port and reply validator. The first accepted UDP response
cancels the remaining UDP work. TCP candidates and DNS-SD can continue while
the watcher stays open.

```python
import allblue as ab
from allblue import net

link = next(row for row in net.interfaces() if row.bind.local_ip == selected_address)
options = ab.NetDiscoveryOptions(bind=link.bind, stop_udp_on_first_match=True, udp_probes=(
    ab.UdpProbeSpec(port, query, ab.UdpProbeTarget.DIRECTED_BROADCAST, "192.168.4.0/24"),
    ab.UdpProbeSpec(port, query, ab.UdpProbeTarget.DIRECTED_BROADCAST, "192.168.5.0/24", start_after=0.3),
    ab.UdpProbeSpec(port, query, ab.UdpProbeTarget.HOST_SWEEP, "192.168.4.0/28",
                    interval=0.1, start_after=0.7, max_hosts=14),
))
def accepted(device):
    return is_printer_reply(device.detail.raw_probe_response)

with ab.discover(ab.Transport.NET, filter=accepted, net=options) as devices:
    printer = next(devices, None)
```

Async consumers use `await net.async_interfaces()` and
`async with await ab.async_discover_net(options, accepted) as devices`.
Both iterators preserve observations queued before completion and raise
typed exceptions for asynchronous backend errors.

A process route is separate from an ALLBlue socket binding. On a capable
native host, use `with net.ProcessNetworkBinding.acquire(wifi=wifi, interactive=True):`
around code that opens its own sockets, or pass `binding=selected` for an
existing OS network. Async callers use
`async with await net.ProcessNetworkBinding.acquire_async(binding=selected):`.
The published Windows, macOS and Linux runtimes raise `UnsupportedError`.

### Classic accessory preparation

On macOS, `allblue.classic.watch_accessories()` observes later attach and detach changes. Use `with` or `async with` to stop the observer. The iOS picker requires a host with an iOS ExternalAccessory native library and a running UI loop. The distributed Python wheels use the desktop matrix above. `show_accessory_picker()` and `show_accessory_picker_async()` raise `UnsupportedError` on non-iOS hosts. Watching on Linux and Windows also raises `UnsupportedError`.

```python
with allblue.classic.watch_accessories() as updates:
    # Consume updates on an observer thread, or use async with and async for.
    allblue.classic.show_accessory_picker()  # Call from a background thread on iOS.
    devices = allblue.devices(allblue.Transport.CLASSIC)
    selected, = (device for device in devices if device.id == selected_id)
    with allblue.open(allblue.ClassicEndpoint(
        device_id=selected.id, mfi_protocol=declared_protocol
    )) as channel:
        channel.write(payload)
```

The async flow awaits `show_accessory_picker_async()` and `open_async()`. Declare the protocol in `UISupportedExternalAccessoryProtocols`. Set `rfcomm_channel` only for an endpoint with a direct RFCOMM listener.

### Check and request access

`access_status()` reads readiness without prompting. Call `request_access()` in the user's Authorize action. Its result has an endpoint when ready and resolved. Use `interactive=True` on the explicit `open()` or `discover()` if access requires the actual operation.

```python
request = allblue.AccessRequest.open(endpoint)
status = allblue.access_status(request)
show_status(status.status)
status.close()

# In the user's Authorize action.
prepared = await allblue.request_access_async(request, timeout=10)
try:
    if prepared.status == allblue.AccessStatus.READY and prepared.endpoint is not None:
        async with await allblue.open_async(prepared.endpoint, interactive=False) as channel:
            await channel.write(payload)
finally:
    prepared.close()
```

The same request type supports `AccessRequest.discover(transport)` and `AccessRequest.select(template)`. The async discovery starter is `await discover_async(transport, interactive=True)`. Close the watcher or use an `async with` block.

### Scoped Classic pairing

Use `AccessRequest.pair(endpoint)` for the host-default flow. The optional
`handler=` is available on Linux BlueZ, Windows WinRT and macOS IOBluetooth.
Android bonding uses system UI. Apple MFi uses ExternalAccessory selection.
Supplying a handler to those host-owned paths produces `AccessStatus.UNSUPPORTED`.

```python
async def answer(prompt: allblue.PairingPrompt) -> allblue.PairingReply:
    if prompt.kind == allblue.PairingKind.REQUEST_PIN:
        pin = await ui.request_pin(prompt.device_id)
        return allblue.PairingReply.pin(pin) if pin else allblue.PairingReply.cancel()
    if prompt.kind == allblue.PairingKind.DISPLAY_PIN:
        ui.show_pin(prompt.device_id, prompt.display_pin)
        return allblue.PairingReply.accept()
    confirmed = await ui.confirm(prompt.device_id, prompt.passkey)
    return allblue.PairingReply.accept() if confirmed else allblue.PairingReply.reject()

request = allblue.AccessRequest.pair(allblue.ClassicEndpoint(device_id=selected_id), handler=answer)
status = await allblue.access_status_async(request)
ui.show_pairing_status(status.status)

# In the user's Pair action.
paired = await allblue.request_access_async(request, timeout=30)
try:
    if paired.status == allblue.AccessStatus.READY and paired.endpoint is not None:
        async with await allblue.open_async(paired.endpoint, interactive=False) as channel:
            await channel.write(payload)
finally:
    paired.close()
```

For `request_access()`, supply a regular synchronous function. Synchronous
handlers run on a worker thread. Coroutine handlers run on the calling asyncio
loop and are cancelled when their prompt ends. A late response cannot resume
pairing. Host UI uses the system event loop.

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
