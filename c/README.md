![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue C11 & C++17 SDK

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Standards](https://img.shields.io/badge/Standards-C11%20%7C%20C%2B%2B17%20RAII-00599c.svg)](https://github.com/fewensa/allblue/tree/main/c)
[![CMake 3.19+](https://img.shields.io/badge/CMake-3.19%2B%20%7C%20pkg--config-0a7ea4.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — Universal Harbor (C11 ABI v1 & C++17 RAII)**: Zero-dependency C11 headers (`allblue.h`, `allblue_hid.h`) and header-only C++17 RAII wrappers (`allblue.hpp`, `allblue_hid.hpp`) with symmetric throwing and `-fno-exceptions` APIs.

The `c/` SDK is the canonical native ABI v1 boundary (`allblue_abi_version() == 1u`) and C++17 wrapper over **ALLBlue**'s compact zero-Tokio native core. It ships CMake `FetchContent` / `find_package(ALLBlue CONFIG REQUIRED)` and `pkg-config` integration, automatic SHA-256 verified prebuilt binary fetching (`FetchPrebuilt.cmake`), and full support for `-fno-exceptions -fno-rtti` embedded and systems toolchains.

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

## Apple Classic accessories

Register before taking the initial Classic device snapshot. On iOS, call the system picker on a background thread while the app's main run loop is running. After it returns, refresh the snapshot and let the user choose a connection ID and a protocol declared in `UISupportedExternalAccessoryProtocols`.

```cpp
auto changes = allblue::classic::watch_accessories();
allblue::classic::show_accessory_picker(); // iOS
auto connected = allblue::ALLBlue::devices(allblue::Transport::Classic);
// selected_id and protocol come from the user's choice among connected accessories.
auto channel = allblue::ALLBlue::open(allblue::ClassicEndpoint::mfi(selected_id, protocol));
channel.write(payload);
channel.close();
```

`changes.next()` yields attachment and removal events. Destruction releases the observer. The no-exception equivalents are `watch_accessories_nothrow`, `show_accessory_picker_nothrow`, and `next_nothrow`. macOS supports ExternalAccessory observation on capable hosts. The system Bluetooth accessory picker requires iOS. An RFCOMM channel number selects a different Classic service on supporting hosts.

## Exported Targets

| Marine Codename | Hardware Bus | C11 Header | C++17 Header | CMake Targets |
| :--- | :--- | :--- | :--- | :--- |
| **Flying Fish** | **BLE** *(GATT Central)* | `<allblue/allblue.h>` | `<allblue/allblue.hpp>` | `ALLBlue::c` · `ALLBlue::cpp` |
| **Sharktooth** | **Bluetooth Classic** *(SPP / MFi)* | `<allblue/allblue.h>` | `<allblue/allblue.hpp>` | `ALLBlue::c` · `ALLBlue::cpp` |
| **Remora** | **USB** *(Bulk / Vendor / Printer)* | `<allblue/allblue.h>` | `<allblue/allblue.hpp>` | `ALLBlue::c` · `ALLBlue::cpp` |
| **Electric Eel** | **Serial** *(UART / CDC-ACM)* | `<allblue/allblue.h>` | `<allblue/allblue.hpp>` | `ALLBlue::c` · `ALLBlue::cpp` |
| **Dolphin** | **Net** *(TCP / UDP)* | `<allblue/allblue.h>` | `<allblue/allblue.hpp>` | `ALLBlue::c` · `ALLBlue::cpp` |
| **Anglerfish** *(HID)* | **HID** *(Discrete Reports)* | `<allblue/allblue_hid.h>` | `<allblue/allblue_hid.hpp>` | `ALLBlue::hid_c` · `ALLBlue::hid_cpp` |

---

## CMake & `pkg-config` Integration

### Option 1: CMake `FetchContent` (Automatic SHA-256 Prebuilt Download)

`c/CMakeLists.txt` (`cmake_minimum_required(VERSION 3.19)`) automatically downloads and SHA-256 verifies the matching host release archive into your local ALLBlue cache when neither `ALLBLUE_LIB_DIR` nor `ALLBLUE_BUILD_FROM_SOURCE` is set:

```cmake
cmake_minimum_required(VERSION 3.19)
project(my_hardware_app LANGUAGES C CXX)

include(FetchContent)
FetchContent_Declare(
    allblue
    URL https://github.com/fewensa/allblue/archive/refs/tags/v0.2.10.tar.gz
    SOURCE_SUBDIR c
)
FetchContent_MakeAvailable(allblue)

add_executable(my_app main.cpp)
target_link_libraries(my_app PRIVATE ALLBlue::cpp ALLBlue::hid_cpp)
```

### Option 2: Installed `find_package(ALLBlue)` & `pkg-config`

```sh
# Install headers, libraries, ALLBlueConfig.cmake, allblue.pc, and allblue-hid.pc
cmake -S c -B build -DCMAKE_INSTALL_PREFIX=/usr/local -DALLBLUE_STATIC=OFF
cmake --build build && cmake --install build

# Compile a C11 consumer via pkg-config
cc -std=c11 app.c $(pkg-config --cflags --libs allblue allblue-hid) -o app
```

```cmake
find_package(ALLBlue 0.2.10 CONFIG REQUIRED)
target_link_libraries(my_c_app PRIVATE ALLBlue::c ALLBlue::hid_c)
```

### CMake Options & Prebuilt Archive Matrix

- **CMake Options**: `-DALLBLUE_STATIC=ON` (link `liballblue.a` / `allblue_static.lib` + OS system frameworks), `-DALLBLUE_ENABLE_HID=ON` (default `ON`), `-DALLBLUE_BUILD_FROM_SOURCE=ON`, `-DALLBLUE_BUILD_TESTS=ON`, `-DALLBLUE_BUILD_EXAMPLES=ON`.
- **Prebuilt Desktop Archives**: `linux-x86_64-gnu`, `linux-aarch64-gnu`, `linux-armv7-gnueabihf`, `macos-universal`, `windows-x86_64`, `windows-aarch64`, `windows-i686` (each containing `include/allblue/*.h`, shared `.so`/`.dylib`/`.dll`, Windows `.dll.lib` import library, and slimmed static `.a`/`_static.lib`), plus `apple-universal.xcframework.zip` and `android-universal.aar` on GitHub Releases.

---

## Architecture & Broadcast-Tee Memory Model

```mermaid
flowchart LR
    HW["Hardware Driver or Custom VTable<br/>BLE · Classic · USB · Serial · Net (TCP / UDP) · allblue_open_custom"]
    TEE(("Broadcast<br/>Tee"))
    TA["Track A · Push Callbacks & Doorbells<br/>allblue_channel_watch / allblue_watcher_open<br/>C++17 ch.watch() -> WatchSubscription"]
    TB["Track B · Pull Ring Buffer<br/>allblue_channel_read / read_exact / try_read<br/>clear_read_buffer() leaves Track A intact"]
    TX["WriteMode Framing<br/>Default (0) · SinglePacket (1) · Chunked (2)<br/>IvtFf03 (3) · CustomFlow (1000)"]

    HW -- "Inbound RX" --> TEE
    TEE --> PACKETS["Packet boundaries · allblue_channel_watch_packets"]
    TEE --> TA
    TEE --> TB
    TX -- "Framed TX" --> HW
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. It reports the concrete transports available in the linked library on this OS. Bit zero is reserved for the aggregate selector and is clear.

```c
uint32_t available = allblue_supported_transports();
int has_ble = (available & ALLBLUE_TRANSPORT_MASK_BLE) != 0;
```

```cpp
auto available = allblue::supported_transports();
bool has_ble = allblue::supports_transport(allblue::Transport::Ble);
```

## Quick Start

### C++17 RAII (`<allblue/allblue.hpp>` & `<allblue/allblue_hid.hpp>`)

`allblue::Channel`, `allblue::WatchSubscription`, `allblue::DiscoverSubscription`, and `allblue::hid::ALLBlueHidDevice` manage handle lifetimes, callback pinning, and re-entrant unregistration automatically:

```cpp
#include <allblue/allblue.hpp>
#include <allblue/allblue_hid.hpp>
#include <chrono>
#include <vector>

void send_and_watch(const std::vector<uint8_t>& payload) {
    using namespace std::chrono_literals;

    // 1. Live BLE discovery — destructor (or .cancel()) calls allblue_discover_stop
    auto scan = allblue::ALLBlue::discover(
        allblue::Transport::Ble,
        [](const allblue::ALLBlueDevice& dev) { (void)dev.to_endpoint(); },
        [](const allblue::ALLBlueDevice& dev) { return dev.name.has_value(); });
    scan.cancel();

    // 2. Open BLE with custom GATT UUIDs and CustomFlowConfig
    auto ch = allblue::ALLBlue::open(
        allblue::BleEndpoint("AA:BB:CC:DD:EE:FF")
            .custom_uuids(
                "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
                "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
                "6e400003-b5a3-f393-e0a9-e50e24dcca9e",
                "6e400004-b5a3-f393-e0a9-e50e24dcca9e")
            .write_mode(allblue::WriteMode::CustomFlow));

    ch.set_custom_flow(allblue::CustomFlowConfig(
        4, 180, [](const uint8_t* pkt, size_t len) -> allblue::FlowDecision {
            if (len >= 2 && pkt[0] == 0xA5) {
                return {.credit_delta = pkt[1], .new_mtu = std::nullopt};
            }
            return {};
        }));

    auto wiretap = ch.watch([](const uint8_t* bytes, size_t len) {
        (void)bytes; (void)len;
    });
    ch.clear_read_buffer();
    ch.write(payload, allblue::WriteMode::CustomFlow);
    std::vector<uint8_t> ack = ch.read_exact(4, 2000ms);
    (void)ack;

    // 3. Standalone HID companion (namespace allblue::hid)
    auto hid_list = allblue::hid::ALLBlueHidDevice::devices(
        [](const allblue::hid::ALLBlueHidInfo& i) { return i.vid == 0x05E0; });
    if (!hid_list.empty()) {
        auto hid = allblue::hid::ALLBlueHidDevice::open(hid_list.front());
        hid.write_output_report(0x01, {0xA0, 0x01, 0x00});
        auto [report_id, data] = hid.read_input_report(64, 2000ms);
        (void)report_id; (void)data;
    }
}
```

### C++17 `-fno-exceptions` Surface (`*_nothrow` & `Result<T>`)

Every throwing operation in `allblue.hpp` and `allblue_hid.hpp` is built atop a `noexcept` `*_nothrow` twin returning `allblue::Result<T>` (`ok()`, `value()`, `error()`), verified in CI with `-fno-exceptions -fno-rtti` and MSVC `/EHs-c- /GR-`:

```cpp
#include <allblue/allblue.hpp>
#include <chrono>

allblue::Result<size_t> usb_ping_noexcept(uint8_t* rx, size_t cap) noexcept {
    using namespace std::chrono_literals;

    auto opened = allblue::ALLBlue::open_nothrow(
        allblue::UsbEndpoint(0x0FE6, 0x811E).backend(allblue::UsbBackend::Auto));
    if (!opened.ok()) return opened.error();

    auto& ch = opened.value();
    const uint8_t cmd[] = {0x10, 0x04, 0x01};
    auto written = ch.write_nothrow(cmd, sizeof(cmd), allblue::WriteMode::Default);
    if (!written.ok()) return written.error();

    return ch.read_nothrow(rx, cap, 2000ms);
}
```

### Pure C11 (`<allblue/allblue.h>`)

Initialize every option struct to zero and set `.struct_size = sizeof(opts)` for ABI forward compatibility:

```c
#include <allblue/allblue.h>
#include <stdio.h>

int serial_query(void) {
    allblue_serial_open_opts_t opts = {
        .struct_size  = sizeof(opts),
        .path         = "/dev/ttyUSB0",
        .baud_rate    = 115200,
        .data_bits    = 8,
        .parity       = 0,
        .stop_bits    = 1,
        .flow_control = 1, /* RTS/CTS */
        .android_fd   = -1,
    };
    allblue_channel_t *ch = NULL;
    allblue_status_t rc = allblue_open_serial(&opts, &ch);
    if (rc != ALLBLUE_OK) {
        fprintf(stderr, "open failed (%d): %s\n", rc, allblue_last_error_message());
        return rc;
    }

    const uint8_t tx[] = "AT+VER?\r\n";
    rc = allblue_channel_write(ch, tx, sizeof(tx) - 1, ALLBLUE_WRITE_DEFAULT);
    uint8_t rx[128];
    size_t n = 0;
    if (rc == ALLBLUE_OK) {
        rc = allblue_channel_read(ch, rx, sizeof(rx), 2000, &n);
    }

    allblue_channel_close(ch);
    allblue_channel_free(ch);
    return rc;
}
```

---

## API Reference Overview

- **C11 Core (`allblue.h`)**:
  - **Open & Custom Drivers**: `allblue_open_ble`, `allblue_open_classic`, `allblue_open_usb`, `allblue_open_serial`, `allblue_open_custom` (`allblue_custom_driver_vtable_t` + `allblue_custom_sink_*`).
  - **Discovery**: `allblue_devices` / `allblue_devices_free`, callback-based `allblue_discover` / `allblue_discover_stop`, and doorbell-based `allblue_discover_watcher_open` / `try_next` / `close`.
  - **Channel (11 Operations + Lifecycle)**: `allblue_channel_state`, `allblue_channel_max_packet_size`, `allblue_channel_write`, `allblue_channel_read`, `allblue_channel_read_exact`, `allblue_channel_try_read`, `allblue_channel_clear_read_buffer`, `allblue_channel_watch` / `watch_state` / `unwatch` (plus doorbell `allblue_watcher_open` / `try_read` / `close`), `allblue_channel_set_custom_flow`, `allblue_channel_close`, `allblue_channel_free`.
  - To open a caller-owned connection, pass an `allblue_custom_driver_v2_t` to `allblue_open_custom_v2` with `ALLBLUE_DRIVER_BORROWED`. In C++, `ALLBlue::open(CustomEndpoint(table))` defaults to borrowed ownership for a v2 driver. Validate before attach. Once attach starts, detach runs even if attach fails. Transferring ownership adds one external close. The driver releases the sink after its callbacks drain. The optional destroy hook releases the bridge context. See the [external echo driver](examples/loopback_driver.h).
  - For a final write report, initialize `allblue_write_report_t report = {0}` and `report.struct_size = sizeof(report)`, then call `allblue_channel_write_report_v2(channel, data, len, mode, on_submitted, context, &report)`. On success of the ABI call, inspect `report.outcome` and `report.status`, including for partial or cancelled writes. `SIZE_MAX` in `submitted_unknown_bytes` means the backend could not establish how many bytes from the attempted packet were submitted. `allblue_channel_cancel_writes(channel)` targets pending writes on this channel. In C++ use `channel.write_report(bytes, on_submitted)` and `channel.cancel_writes()`.
  - A disconnected state callback can call `allblue_channel_disconnect_reason(channel, &kind)`. An open channel returns `ALLBLUE_DISCONNECT_NONE`. After disconnection the first cause persists until the handle is freed. Use `allblue_channel_disconnect_diagnostic` for the optional driver error. In C++ use `channel.disconnect_reason()` or `disconnect_reason_nothrow()`. Native TCP EOF reports `PeerClosed`. Closing a UDP channel locally reports `LocalClose`.
- **C11 HID (`allblue_hid.h`)**: `allblue_hid_devices` / `devices_free`, `allblue_hid_discover` / `discover_stop`, `allblue_hid_open`, `allblue_hid_open_android_fd`, `allblue_hid_open_custom`, `allblue_hid_write_output_report`, `allblue_hid_read_input_report`, `allblue_hid_clear_read_buffer`, `allblue_hid_send_feature_report`, `allblue_hid_get_feature_report`, `allblue_hid_watch_input_reports` / `unwatch`, `allblue_hid_close`, `allblue_hid_free`.
- **C++17 (`allblue.hpp` & `allblue_hid.hpp`)**:
  - `allblue::ALLBlue` (`open` / `open_nothrow`, `devices` / `devices_nothrow`, `discover` / `discover_nothrow`).
  - `allblue::Channel` (`ALLBlueChannel` alias) with symmetric `(uint8_t*, size_t)` and `std::vector<uint8_t>` overloads across `write`, `read`, `read_exact`, and `try_read`, plus `Exception` (`error().status`, `error().message`) and `Result<T>`.
  - `allblue::Endpoint` variant: `BleEndpoint`, `ClassicEndpoint` (`::spp`, `::mfi`), `UsbEndpoint`, `SerialEndpoint`, `CustomEndpoint`.

---

## CMake & Environment Resolver Variables (`FetchPrebuilt.cmake`)

Each setting can be passed either as `-D<NAME>=...` to CMake or as an environment variable:

| Variable | Behavior |
| :--- | :--- |
| `ALLBLUE_LIB_DIR` | Links prebuilt native libraries directly from this directory (`lib/` or `bin/`). |
| `ALLBLUE_BUILD_FROM_SOURCE` | `ON` / `1`: compiles `allblue-ffi` (and `allblue-hid-ffi`) via Cargo (`--profile release-ffi`; use `ALLBLUE_RUST_TARGET` when cross-compiling). |
| `ALLBLUE_CACHE_DIR` | Overrides the SHA-256 verified archive cache path. |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download`. |
| `ALLBLUE_OFFLINE` | `ON` / `1`: disables network downloads; requires `ALLBLUE_LIB_DIR`, source build, or warm cache. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Discovery activity

```cpp
auto state = allblue::ALLBlue::watch_discovery_state(allblue::Transport::Net);
auto initial = state.next();  // Current Boolean.
auto scan = allblue::ALLBlue::discover_net(config, on_service);
bool running = allblue::ALLBlue::is_discovering(allblue::Transport::Net);
scan.cancel();
state.stop();
```

C11 callers acquire a watcher using `allblue_watch_discovery_state`, then read
the initial state and transitions with `allblue_discovery_state_next`. A waiting
read wakes when another thread calls `allblue_discovery_state_stop`. Free the
watcher after its readers return. Querying `allblue_is_discovering` is passive.


A vendor-managed GATT connection can set the trailing `gatt` pointer on
`allblue_custom_driver_v2_t` before calling `allblue_open_custom_v2`. Supply
the resolved profile, a single-read callback, and an MTU snapshot. The read
callback receives service UUID (or NULL), characteristic UUID, timeout in ms,
destination, capacity and output count. The MTU callback receives the shared
flow controller’s peer limit (zero if unavailable). Set `observes_mtu` only
when successive snapshots can observe the live connection. Both tables are
copied at open. Synchronize concurrent operations and wake pending reads when
detaching. See the [public C adapter test](tests/custom_gatt.h).

### BLE observations, GATT and paced writes

```cpp
using namespace allblue;
using namespace std::chrono_literals;
auto states = ble::watch_adapter_state();
auto initial = states.next(2s);
auto ep = BleEndpoint(device.id)
    .profile_candidates({{BleUuidMatch::prefix("0000fff0"), BleUuidMatch::exact("fff1")}})
    .inter_chunk_delay(8ms).preferred_mtu(247).write_stall_timeout(3s);
auto channel = ALLBlue::open(ep);
auto gatt = channel.ble().value();
auto profile = gatt.profile_info();
auto status = gatt.read_characteristic("2a19", "180f", 2s);
auto limits = gatt.mtu();
states.cancel();
```

The same operations have `_nothrow` counterparts returning `Result<T>`. The observer owns its native subscription. Cancel it to wake a pending `next` and join the caller before destroying the observer. The BLE capability shares the channel handle and observes close. A custom endpoint supplying a GATT table exposes the same capability. Each active read allocates an ATT-sized buffer and issues one native call. `watch_mtu()` reports unsupported on a backend without observable limit changes. For IVT, enable `ivt_fallback_on_credit_timeout(true)` to continue a stalled write with its unsent suffix.

C11 consumers use the versioned fields on `allblue_ble_open_opts_t` and the matching `allblue_ble_*` calls. Advertising accessors borrow the original device. Copy bytes before releasing it. C++ device values already own these copies.

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
