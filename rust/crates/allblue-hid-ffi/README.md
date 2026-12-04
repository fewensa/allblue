![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-hid-ffi

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)
[![ABI: C11 v1](https://img.shields.io/badge/HID_C11_ABI-v1-0a7ea4.svg)](https://github.com/fewensa/allblue/blob/main/c/include/allblue/allblue_hid.h)

> **ALLBlue Marine Codename — Anglerfish Harbor (HID C11 ABI v1)**: Standalone C11 shared and static library (`liballblue_hid` / [`c/include/allblue/allblue_hid.h`](https://github.com/fewensa/allblue/blob/main/c/include/allblue/allblue_hid.h)) backing ALLBlue's discrete HID companion packages across 9 non-Rust languages.

`allblue-hid-ffi` wraps [`allblue-hid`](https://github.com/fewensa/allblue/tree/main/rust/crates/allblue-hid) behind a panic-safe ISO C11 ABI (`cdylib`, `staticlib`, `rlib`) for C/C++17, Dart/Flutter (`allblue_hid`), Go (`go/hid`), Python (`allblue-hid`), TypeScript/Node.js (`@allbluex/hid`), Java/Kotlin/Android, Zig, C#/.NET (`ALLBlue.Hid`), and Swift.

---

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **HID** *(Discrete HID reports)* | ✅ | — | ✅ | ✅ | ✅ |

---

## Independent Binary Artifact

`allblue-hid-ffi` builds into its own standalone binary (`liballblue_hid.so`, `liballblue_hid.dylib`, `allblue_hid.dll`, `liballblue_hid.a`, `ALLBlueHid.xcframework`) with **zero dependency on `allblue-core` or `tokio`**:
- Byte-stream applications linking `liballblue` incur zero binary overhead for HID stacks.
- HID-only applications linking `liballblue_hid` incur zero binary overhead for BLE, Classic Bluetooth, USB Bulk, or Serial stacks.
- Enforces `unsafe_op_in_unsafe_fn = "deny"`, `clippy::undocumented_unsafe_blocks = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.

---

## Building & Static Archive Slimming

```sh
# Build shared and static HID libraries
cargo build --manifest-path rust/Cargo.toml -p allblue-hid-ffi --profile release-ffi

# Pre-link and strip static archive so only public allblue_hid_* symbols remain exported
./scripts/slim-staticlib.sh --crate allblue-hid \
  --input rust/target/release-ffi/liballblue_hid.a \
  --output dist/liballblue_hid.a

# Verify c/include/allblue/allblue_hid.h against C11 and C++17 -Wpedantic -Werror
./scripts/gen-headers.sh --verify
```

---

## C11 Handle & Dual-Mode Report Watcher Architecture

```mermaid
flowchart LR
    OPEN["allblue_hid_open(path)<br/>allblue_hid_open_android_fd(fd, iface)<br/>allblue_hid_open_custom(&vtable)"]
    DEV["allblue_hid_device_t*"]
    IO["Discrete Report I/O (Track B + Outbound)<br/>write_output_report · read_input_report<br/>clear_read_buffer · send/get_feature_report"]
    CB["Track A Callback Subscription<br/>allblue_hid_watch_input_reports<br/>allblue_hid_unwatch"]
    DB["Track A Doorbell Queue<br/>allblue_hid_watcher_open(on_readable)<br/>allblue_hid_watcher_try_read / close"]

    OPEN --> DEV
    DEV --> IO
    DEV --> CB
    DEV --> DB
```

Timeout semantics on `allblue_hid_read_input_report`:
- `timeout_ms < 0` (e.g. `-1`): waits indefinitely until a report arrives or the device closes.
- `timeout_ms == 0`: non-blocking poll (`ALLBLUE_HID_ERR_TIMEOUT` if empty).
- `timeout_ms > 0`: bounded wait in milliseconds. If `cap` is smaller than the queued report payload, `ALLBLUE_HID_ERR_PACKET_TOO_BIG` is returned and the report remains queued so the caller can retry with a larger buffer.

---

## Exported C11 Symbol Reference (`allblue_hid.h`)

| Group | Exported C Functions |
| :--- | :--- |
| **Diagnostics** | `allblue_hid_last_error_message` |
| **Snapshot & Hotplug Discovery** | `allblue_hid_devices`, `allblue_hid_devices_free`, `allblue_hid_discover`, `allblue_hid_discover_stop`, `allblue_hid_discover_watcher_open`, `allblue_hid_discover_watcher_try_next`, `allblue_hid_discover_watcher_close` |
| **Open & Lifecycle** | `allblue_hid_open`, `allblue_hid_open_android_fd`, `allblue_hid_open_custom`, `allblue_hid_close`, `allblue_hid_free` |
| **Discrete Report I/O** | `allblue_hid_write_output_report`, `allblue_hid_read_input_report`, `allblue_hid_clear_read_buffer`, `allblue_hid_send_feature_report`, `allblue_hid_get_feature_report` |
| **Track A Input Watchers** | `allblue_hid_watch_input_reports`, `allblue_hid_unwatch`, `allblue_hid_watcher_open`, `allblue_hid_watcher_try_read`, `allblue_hid_watcher_close` |
| **Custom Driver Input Sink** | `allblue_hid_input_sink_push`, `allblue_hid_input_sink_disconnect`, `allblue_hid_input_sink_free` |

---

## Output progress and cancellation

Call `allblue_hid_prepare_output_write` before dispatching a write to a worker. Execute the ticket once with `allblue_hid_prepared_output_write_report`, then release it with `allblue_hid_prepared_write_free`. Pass the original report ID separately from its payload. Each call sends one discrete report. Counts exclude the report ID and any platform padding. Initialize the result's `struct_size` before calling.

A successful ABI call fills the operation's `status` and `outcome`, including for failed and cancelled writes. `confirmed_bytes` records the known prefix at the reported confirmation level. `submitted_unknown_bytes == SIZE_MAX` means the backend cannot measure the uncertain count. `unsubmitted_bytes` records the known unsent tail.

`allblue_hid_cancel_writes` covers tickets prepared before the cutoff, including writes still waiting in a managed scheduler. Later tickets can send normally. Windows overlapped writes and Android interrupt transfers can cancel and drain the individual pending operation. Linux hidraw, macOS IOHID, Android control transfers and legacy custom writers can finish an already executing system or driver call before reporting cancellation. The report retains any confirmed bytes.

Linux hidraw observes a completed host write and Windows observes an accepted overlapped submission. On these paths the optional submission callback runs once when that boundary is observed. macOS IOHID and Android return OS-level completion. The legacy custom writer returns driver-level confirmation. These completion-only paths leave `observes_submission` clear.

## C11 Usage Example

```c
#include <allblue/allblue_hid.h>
#include <stdio.h>

static uint8_t match_vendor_page(const allblue_hid_info_t *info, void *user_data) {
    (void)user_data;
    return (info->vid == 0x1209 && info->usage_page == 0xFF00) ? 1u : 0u;
}

static void on_input_report(uint8_t report_id, const uint8_t *payload, size_t len, void *user_data) {
    (void)payload;
    (void)user_data;
    printf("Track A report 0x%02X (%zu bytes)\n", report_id, len);
}

int exchange_hid_reports(void) {
    allblue_hid_info_t *list = NULL;
    size_t count = 0;
    if (allblue_hid_devices(match_vendor_page, NULL, &list, &count) != ALLBLUE_HID_OK || count == 0) {
        allblue_hid_devices_free(list, count);
        return -1;
    }

    allblue_hid_device_t *dev = NULL;
    allblue_hid_status_t st = allblue_hid_open(list[0].path, &dev);
    allblue_hid_devices_free(list, count);
    if (st != ALLBLUE_HID_OK) {
        fprintf(stderr, "HID open failed: %s\n", allblue_hid_last_error_message());
        return (int)st;
    }

    uint64_t watch_id = 0;
    allblue_hid_watch_input_reports(dev, on_input_report, NULL, &watch_id);

    /* Send Feature report (ID 0x02) and Output report (ID 0x01) */
    const uint8_t feat[] = {0x01, 0x64, 0x00};
    allblue_hid_send_feature_report(dev, 0x02, feat, sizeof(feat));

    allblue_hid_clear_read_buffer(dev);
    const uint8_t out_rep[] = {0xA0, 0x01, 0x02, 0x03};
    size_t written = 0;
    allblue_hid_write_output_report(dev, 0x01, out_rep, sizeof(out_rep), &written);

    /* Pull next discrete Input report from Track B (2000 ms timeout) */
    uint8_t in_id = 0;
    uint8_t in_buf[64] = {0};
    size_t in_len = 0;
    st = allblue_hid_read_input_report(dev, &in_id, in_buf, sizeof(in_buf), 2000, &in_len);

    allblue_hid_unwatch(dev, watch_id);
    allblue_hid_close(dev);
    allblue_hid_free(dev);
    return (st == ALLBLUE_HID_OK) ? 0 : (int)st;
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
