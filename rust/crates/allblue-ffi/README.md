![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-ffi

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)
[![ABI: C11 v1](https://img.shields.io/badge/C11_ABI-v1-0a7ea4.svg)](https://github.com/fewensa/allblue/blob/main/c/include/allblue/allblue.h)

> **ALLBlue Marine Codename — Universal Harbor (C11 ABI v1)**: Exposes the entire ALLBlue byte-stream engine as `liballblue` (`cdylib`, `staticlib`, `rlib`) behind ISO C11 header [`c/include/allblue/allblue.h`](https://github.com/fewensa/allblue/blob/main/c/include/allblue/allblue.h).

`allblue-ffi` is the native C11 binary boundary powering ALLBlue's C/C++17, Dart/Flutter, Go, Python, TypeScript/Node.js, Java/Kotlin/Android, Zig, C#/.NET, and Swift SDKs.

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

---

## When to Use `allblue-ffi`

- **Rust applications** should depend on [`allblue`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue) directly rather than crossing the C ABI.
- **C/C++ consumers and FFI binding authors** link against `liballblue` (`liballblue.so`, `liballblue.dylib`, `allblue.dll`, `liballblue.a`, or `ALLBlue.xcframework`) and include `allblue/allblue.h` (`ALLBLUE_ABI_VERSION == 1u`).

### Boundary Safety & Minimal Binary Footprint

- **Panic-Free ABI**: Every `extern "C"` entrypoint traps Rust panics at the boundary, maps failures to `allblue_status_t` (`0` = `ALLBLUE_OK`, `-1..-10` = `ALLBLUE_ERR_*`), and records thread-local diagnostics via `allblue_last_error_message()`.
- **Forward-Compatible Option Structs**: Every input option struct (`allblue_ble_open_opts_t`, `allblue_classic_open_opts_t`, `allblue_usb_open_opts_t`, `allblue_serial_open_opts_t`, `allblue_custom_flow_t`, `allblue_custom_driver_vtable_t`) begins with `uint32_t struct_size;`.
- **Compact Zero-Tokio Native Library**: Built with `--profile release-ffi` (`opt-level = "z"`, fat LTO, `panic = "abort"`, symbol stripping) and pre-linked via `scripts/slim-staticlib.sh` for minimal shared and static library footprints across desktop and mobile targets.

---

## Cargo Features & Building from Source

| Feature | Default | Enables |
| :--- | :---: | :--- |
| `ble` | Yes | `allblue_open_ble` + `ALLBLUE_TRANSPORT_BLE` discovery |
| `classic` | Yes | `allblue_open_classic` + `ALLBLUE_TRANSPORT_CLASSIC` discovery |
| `usb` | Yes | `allblue_open_usb` + `ALLBLUE_TRANSPORT_USB` discovery |
| `serial` | Yes | `allblue_open_serial` + `ALLBLUE_TRANSPORT_SERIAL` discovery |
| `libusb` | No | Enables `usb` + `allblue-usb/libusb` (`ALLBLUE_USB_BACKEND_LIBUSB`) |

```sh
# Build shared and static libraries (liballblue.so/.dylib/.a, allblue.dll)
cargo build --manifest-path rust/Cargo.toml -p allblue-ffi --profile release-ffi

# Pre-link and strip static archive so only public allblue_* symbols remain exported
./scripts/slim-staticlib.sh --crate allblue \
  --input rust/target/release-ffi/liballblue.a \
  --output dist/liballblue.a

# Regenerate / verify c/include/allblue/allblue.h under -std=c11 and -std=c++17 -Wpedantic -Werror
./scripts/gen-headers.sh --verify
```

---

## C11 Handle & Dual-Mode Watcher Architecture

`allblue-ffi` exposes **both** direct C function-pointer callbacks (ideal for C, C++, Go, Zig, Rust) and **zero-borrow doorbell queues** (`allblue_watcher_t`, `allblue_discover_watcher_t` — ideal for Dart `NativeCallable.listener`, Python `asyncio`, and Swift structured concurrency):

```mermaid
flowchart LR
    OPEN["allblue_open_{ble,classic,usb,serial,tcp,udp,custom}"]
    CH["allblue_channel_t*"]
    TB["Track B Pull API<br/>allblue_channel_read / read_exact<br/>try_read / clear_read_buffer"]
    TACB["Track A Callback API<br/>allblue_channel_watch / watch_state<br/>allblue_channel_unwatch (drains externally)"]
    TADB["Track A Doorbell Queue<br/>allblue_watcher_open(on_readable)<br/>allblue_watcher_try_read / close"]

    OPEN --> CH
    CH --> PACKETS["allblue_channel_watch_packets · packet boundaries"]
    CH --> TB
    CH --> TACB
    CH --> TADB
```

---

## Exported C11 Symbol Reference (`allblue.h`)

| Group | Exported C Functions |
| :--- | :--- |
| **Version & Diagnostics** | `allblue_abi_version`, `allblue_version_string`, `allblue_last_error_message` |
| **Snapshot & Live Discovery** | `allblue_devices`, `allblue_devices_free`, `allblue_discover`, `allblue_discover_stop`, `allblue_discover_watcher_open`, `allblue_discover_watcher_try_next`, `allblue_discover_watcher_close` |
| **Native Openers** | `allblue_open_ble`, `allblue_open_classic`, `allblue_open_usb`, `allblue_open_serial` |
| **Custom Driver Vtable** | `allblue_open_custom`, `allblue_custom_sink_push_data`, `allblue_custom_sink_push_flow_control`, `allblue_custom_sink_notify_write_ready`, `allblue_custom_sink_notify_state`, `allblue_custom_sink_free` |
| **Channel I/O & Flow** | `allblue_channel_state`, `allblue_channel_max_packet_size`, `allblue_channel_write`, `allblue_channel_read`, `allblue_channel_read_exact`, `allblue_channel_try_read`, `allblue_channel_clear_read_buffer`, `allblue_channel_set_custom_flow`, `allblue_channel_close`, `allblue_channel_free` |
| **Track A Watchers** | `allblue_channel_watch`, `allblue_channel_watch_state`, `allblue_channel_unwatch`, `allblue_watcher_open`, `allblue_watcher_try_read`, `allblue_watcher_close` |

---

## C11 Usage Example

```c
#include <allblue/allblue.h>
#include <stdio.h>

static uint8_t match_usb_vendor(const allblue_device_t *dev, void *user_data) {
    (void)user_data;
    return (dev->vid == 0x0FE6) ? 1u : 0u;
}

static void on_wire_tap(const uint8_t *data, size_t len, void *user_data) {
    (void)data;
    (void)user_data;
    printf("Track A observed %zu bytes\n", len);
}

int query_printer(void) {
    allblue_device_t *devs = NULL;
    size_t count = 0;
    if (allblue_devices(ALLBLUE_TRANSPORT_USB, match_usb_vendor, NULL, &devs, &count) == ALLBLUE_OK) {
        allblue_devices_free(devs, count);
    }

    allblue_usb_open_opts_t opts = {
        .struct_size = sizeof(allblue_usb_open_opts_t),
        .vid = 0x0FE6,
        .pid = 0x811E,
        .serial_number = NULL,
        .interface_number = -1,
        .in_endpoint = -1,
        .out_endpoint = -1,
        .backend = ALLBLUE_USB_BACKEND_AUTO,
        .android_fd = -1,
        .open_timeout_ms = 5000,
        .ring_capacity = 65536,
    };

    allblue_channel_t *ch = NULL;
    if (allblue_open_usb(&opts, &ch) != ALLBLUE_OK) {
        fprintf(stderr, "Open failed: %s\n", allblue_last_error_message());
        return -1;
    }

    uint64_t watch_id = 0;
    allblue_channel_watch(ch, on_wire_tap, NULL, &watch_id);

    /* Track B clear + single-packet write + exact 4-byte response read */
    allblue_channel_clear_read_buffer(ch);
    const uint8_t cmd[] = {0x10, 0x04, 0x01};
    allblue_channel_write(ch, cmd, sizeof(cmd), ALLBLUE_WRITE_SINGLE_PACKET);

    uint8_t reply[4] = {0};
    allblue_status_t st = allblue_channel_read_exact(ch, reply, sizeof(reply), 2000);

    allblue_channel_unwatch(ch, watch_id);
    allblue_channel_close(ch);
    allblue_channel_free(ch);
    return (st == ALLBLUE_OK) ? 0 : (int)st;
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.

## Transport Capabilities

The query is synchronous and does not prompt for permissions. It reports the concrete transports available in the linked library on this OS. Build with `--no-default-features --features wireless` for BLE, Classic, and network.

```c
uint32_t available = allblue_supported_transports();
int has_usb = (available & ALLBLUE_TRANSPORT_MASK_USB) != 0;
```
