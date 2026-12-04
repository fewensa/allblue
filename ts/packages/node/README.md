![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/node

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm](https://img.shields.io/npm/v/@allbluex/node?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/node)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Node-API](https://img.shields.io/badge/Node--API-v8%20Prebuilt-339933.svg)](https://nodejs.org/api/n-api.html)

> **ALLBlue Marine Codename — Deep-Water Cruiser (Node.js & Electron Native Runtime)**: Direct OS-native access to *Flying Fish* (BLE), *Sharktooth* (Classic SPP / MFi), *Remora* (USB), and *Electric Eel* (Serial) over ABI-stable Node-API v8.

`@allbluex/node` is the native desktop and server runtime for **ALLBlue** targeting **Node.js >= 18** and **Electron** main/utility processes. It bundles precompiled `allblue_node.node` N-API v8 addons for all 6 major OS/CPU targets — requiring **zero `node-gyp`, Python, CMake, or C compiler** at install time — and pairs them with a SHA-256 verified resolver for the compact `liballblue` C11 dynamic library.

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi ExternalAccessory)* | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ |

---

## Classic accessory changes on macOS

`ALLBlue.classic.watchAccessories()` streams ExternalAccessory attachment and removal on capable macOS hosts. Register before reading the connected-device snapshot. Pass the selected connection ID and app-declared protocol to ordinary Classic open.

```ts
const updates = ALLBlue.classic.watchAccessories().getReader();
try {
  const { value } = await updates.read();
  if (value?.attached) {
    const channel = await ALLBlue.open({
      transport: "classic", deviceId: value.device.id, mfiProtocol: declaredProtocol,
    });
    try { await channel.write(payload); } finally { await channel.close(); }
  }
} finally { await updates.cancel(); }
```

The system accessory picker requires iOS. Node desktop reports `UnsupportedError` for `ALLBlue.classic.showAccessoryPicker()`. Web and MiniApp report `UnsupportedError` for both operations because their host APIs do not expose ExternalAccessory.

## Installation

```sh
npm install @allbluex/node
# or
pnpm add @allbluex/node
```

> Building an isomorphic library that runs in both Node.js and browsers? Install [`allbluex`](https://www.npmjs.com/package/allbluex) instead. For discrete HID reports (`Output` / `Input` / `Feature`), install [`@allbluex/hid`](https://www.npmjs.com/package/@allbluex/hid).

---

## Native Architecture & 6-Platform N-API v8 Prebuilds

```mermaid
flowchart TD
    JS["Node.js 18+ / Electron Process (ESM & CJS)"]
    ADDON["Bundled N-API v8 Prebuild (prebuilds/<platform>-<arch>/allblue_node.node)"]
    RES["4-Step SHA-256 Verified Resolver (liballblue.so / .dylib / allblue.dll)"]
    BLE["WinRT / CoreBluetooth / BlueZ BLE"]
    CLS["Winsock / IOBluetooth / BlueZ RFCOMM"]
    USB["UsbPrint + WinUSB + IOKit + usbfs + libusb"]
    SER["Win32 Overlapped COM / POSIX termios"]

    JS --> ADDON --> RES
    NET["@allbluex/net"] --> JS
    RES --> DOLPHIN["allblue-net (Dolphin): TCP/UDP, discovery and hotspot"]
    RES --> BLE & CLS & USB & SER
```

### Bundled N-API v8 Targets & OS Transport Drivers

| Prebuild Directory | Release Archive Target | BLE | Classic SPP | USB | Serial |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `prebuilds/win32-x64` | `windows-x86_64` | WinRT `GattSession` | Winsock2 RFCOMM | `UsbPrint` -> `WinUSB` -> `libusb` | Win32 Overlapped `COM` |
| `prebuilds/win32-arm64` | `windows-aarch64` | WinRT `GattSession` | Winsock2 RFCOMM | `UsbPrint` -> `WinUSB` -> `libusb` | Win32 Overlapped `COM` |
| `prebuilds/darwin-arm64` | `macos-universal` | CoreBluetooth GCD | `IOBluetooth` / MFi EA | `IOKit` + `libusb` | POSIX `termios` (`IOSSIOSPEED`) |
| `prebuilds/darwin-x64` | `macos-universal` | CoreBluetooth GCD | `IOBluetooth` / MFi EA | `IOKit` + `libusb` | POSIX `termios` (`IOSSIOSPEED`) |
| `prebuilds/linux-x64` | `linux-x86_64-gnu` | BlueZ D-Bus + Socket | BlueZ `Profile1` / RFCOMM | `usbfs` + `libusb` | POSIX `termios2` (`BOTHER`) |
| `prebuilds/linux-arm64` | `linux-aarch64-gnu` | BlueZ D-Bus + Socket | BlueZ `Profile1` / RFCOMM | `usbfs` + `libusb` | POSIX `termios2` (`BOTHER`) |

Because `allblue_node.node` targets stable **Node-API v8**, the exact same `.node` binary loads cleanly across Node.js 18, 20, 22, 24+ and Electron without `electron-rebuild`.

---

## 4-Step `liballblue` Binary Resolver & `ALLBLUE_*` Environment Variables

During `postinstall` (and lazily on first `ALLBlue` call if skipped via `--ignore-scripts`), `@allbluex/node` resolves `liballblue` in four deterministic steps:

1. **`ALLBLUE_LIB_DIR` Override**: Loads `liballblue.so` / `liballblue.dylib` / `allblue.dll` (or `liballblue_ffi.*` / `allblue_ffi.dll`) directly from the given directory — ideal for air-gapped containers, Nix/distro packaging, and CI.
2. **`ALLBLUE_BUILD_FROM_SOURCE=1`**: Runs an offline local `cargo build -p allblue-ffi --offline --profile release-ffi` inside an ALLBlue monorepo checkout (honouring `CARGO_TARGET_DIR`).
3. **Verified Local Cache Hit**: Checks `ALLBLUE_CACHE_DIR` against its `.complete` SHA-256 marker (`~/.cache/allblue` on Linux, `~/Library/Caches/allblue` on macOS, `%LOCALAPPDATA%\allblue\cache` on Windows).
4. **Locked SHA-256 Pinned Release Download**: Acquires an OS file lock (`addon().lock(fd)`) so parallel `pnpm` / worker processes never race, downloads the version-matched release archive, verifies its SHA-256 against locked pins, extracts to a staging folder, `fsync`s `.complete`, and atomically renames into place.

| Environment Variable | Default | Purpose |
| :--- | :--- | :--- |
| `ALLBLUE_LIB_DIR` | *(unset)* | Directory containing a pre-provisioned `liballblue` shared library |
| `ALLBLUE_BUILD_FROM_SOURCE` | *(unset)* | Set to `1` or `true` to compile `allblue-ffi` locally via Cargo (`--offline`) |
| `ALLBLUE_CACHE_DIR` | OS cache dir | Custom root directory for cached & verified native libraries |
| `ALLBLUE_MIRROR_URL` | GitHub Releases | Custom artifact mirror base URL (`<MIRROR>/v<version>/<asset>`) |
| `ALLBLUE_OFFLINE` | *(unset)* | Set to `1` to forbid network downloads and fail fast on cache miss |

---

## Node.js Usage Examples

### 1. Cross-Transport Snapshot & Live Hotplug / Radio Discovery

```ts
import { ALLBlue } from "@allbluex/node";

// Immediate snapshot across all OS transports ("all" | "ble" | "classic" | "usb" | "serial")
const pairedClassic = await ALLBlue.devices({
  transport: "classic",
  filter: (d) => d.detail.kind === "classic" && d.detail.paired,
});

// Continuous BLE scan + USB/Serial hotplug stream with AbortSignal timeout
for await (const dev of ALLBlue.discover({
  transport: "ble",
  signal: AbortSignal.timeout(10_000),
  filter: (d) => d.detail.kind === "ble" && d.detail.rssi > -75,
})) {
  console.log("Found BLE peripheral:", dev.id, dev.name);
  await using ch = await ALLBlue.open(dev.toEndpoint());
  await ch.write(Uint8Array.of(0x1b, 0x40));
  break; // Exiting the loop immediately stops the native OS scan
}
```

### 2. Driverless Windows USB (`backend: "auto" | "usbprint" | "winusb" | "libusb"`)

On Windows, `backend: "auto"` probes the native inbox `usbprint.sys` bidirectional `FILE_FLAG_OVERLAPPED` pipe first, then `WinUSB`, then `libusb` — communicating with USB printers and vendor bulk devices **without replacing system printer drivers**:

```ts
import { ALLBlue } from "@allbluex/node";

await using usb = await ALLBlue.open({
  transport: "usb",
  vid: 0x0fe6,
  pid: 0x811e,
  backend: "auto",
  openTimeoutMs: 5_000,
});

await usb.clearReadBuffer();
await usb.write(Uint8Array.of(0x10, 0x04, 0x01));
const status = await usb.readExact(1, { timeoutMs: 2_000 });
```

### 3. Bluetooth Classic SPP RFCOMM & UART Serial with Broadcast-Tee

```ts
import { ALLBlue } from "@allbluex/node";

// Bluetooth Classic SPP RFCOMM
await using spp = await ALLBlue.open({
  transport: "classic",
  deviceId: "AA:BB:CC:DD:EE:FF",
  sppUuid: "00001101-0000-1000-8000-00805f9b34fb",
  secure: true,
});
await spp.write(new TextEncoder().encode("CLS\r\n"));

// Serial / UART with simultaneous Track A watch() wire-tap & Track B readExact()
await using uart = await ALLBlue.open({
  transport: "serial",
  path: process.platform === "win32" ? "COM3" : "/dev/ttyUSB0",
  baudRate: 921_600,
  dataBits: 8,
  parity: "none",
  stopBits: 1,
  flowControl: "rts-cts",
});

const reader = uart.watch().getReader(); // Track A never steals bytes from Track B
await uart.clearReadBuffer();
await uart.write(Uint8Array.of(0x02, 0x50, 0x49, 0x4e, 0x47, 0x03));
const pong = await uart.readExact(6, { timeoutMs: 1_000 });
await reader.cancel();
```

### 4. Hardware-Free Deterministic Testing (`openCustomLoopback`)

Node channels expose the first terminal cause through `disconnectReason` when
`watchState()` yields `"disconnected"`. Byte and packet watchers default to 256
queued entries per subscriber and drop new entries if a consumer falls behind.
`writeReport(payload, { onSubmitted })` preserves confirmed progress and an
operational error in the same result. `cancelWrites()` cuts off writes already
admitted, including queued jobs. Targeted BLE reports accept `characteristicUuid`
and `withResponse` in the same options.

`@allbluex/node` exports `openCustomLoopback()`, backed by `allblue_open_custom` in `liballblue`, so integration suites can exercise `NodeALLBlueChannel` framing, `watch()`, and `readExact()` in headless CI without physical hardware:

```ts
import { openCustomLoopback } from "@allbluex/node";

await using loopback = await openCustomLoopback();
await loopback.write(Uint8Array.of(1, 2, 3, 4), { mode: "chunked" });
const echoed = await loopback.readExact(4, { timeoutMs: 1_000 });
```

---

## Exported API Summary

`@allbluex/node` re-exports every type, constant, and error class from [`@allbluex/core`](https://www.npmjs.com/package/@allbluex/core), plus:

- `ALLBlue: ALLBlueNamespace` (`open`, `devices`, `discover`)
- `NodeALLBlueChannel` (`implements ALLBlueChannel` & `AsyncDisposable`)
- `openCustomLoopback(): Promise<NodeALLBlueChannel>`

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

After opening a TCP endpoint, call `await channel.netInfo()` for the observed
local and remote addresses and ports. The snapshot remains readable after
close. Missing observations are omitted. Other channel types and native
libraries predating the metadata query report `UnsupportedError`.

### BLE observations and GATT

```ts
const state = await ALLBlue.ble.adapterState();
const states = ALLBlue.ble.watchAdapterState({ signal });
await using channel = await ALLBlue.open({ transport: "ble", deviceId, preferredMtu: 247 });
const profile = await channel.profileInfo();
const limits = await channel.mtu();
const status = await channel.readCharacteristic("ff04", { serviceUuid: "ff00", timeoutMs: 1000 });
```

The BLE channel exposes payload-limit changes through `watchMtu({ signal })`.
Use ordered `profileCandidates` for service-scoped matching and
`interChunkDelayMs` for pacing. IVT writes honor `writeStallTimeoutMs`.
Set `ivtFallbackOnCreditTimeout` to send the remaining suffix when credits stall.

### Open retry and discovery state

```ts
const state = ALLBlue.watchDiscoveryState("serial").getReader();
const devices = ALLBlue.discover({ transport: "serial" }).getReader();
try {
  const current = await state.read();
  const device = await devices.read();
  if (device.value) {
    const channel = await ALLBlue.open(device.value.toEndpoint(), {
      retry: { maxAttempts: 2, delayMs: 300, timeoutMs: 8000 },
    });
    await channel.close();
  }
} finally {
  await devices.cancel();
  await state.cancel();
}
```

Use `await ALLBlue.isDiscovering("all")` for one state read. State observers start no native monitors. The native open control handles access preparation and classified retries under one budget.

## Device access

Use `ALLBlue.accessStatus(request)` to check a prerequisite without prompting.
To authorize a selected endpoint from a user action, use the same request with
`ALLBlue.requestAccess` and open the prepared target.

```ts
const request = AccessRequest.open(device.toEndpoint());
const access = await ALLBlue.requestAccess(request);
if (access.status === "ready" && access.endpoint) {
  const channel = await ALLBlue.open(access.endpoint, { interactive: false });
  await channel.close();
}
```

Connect and discovery prerequisites come from Node's native host. A browser
chooser or a MiniApp host grant is handled by its own runtime.

For Classic pairing with a managed prompt, supply
`AccessRequest.pair(endpoint, { handler, timeoutMs })` to `requestAccess`.
The handler receives a PIN request, confirmation, or display PIN for that
device. Reply once with an acceptance, rejection, cancellation, or supplied
PIN. Omitting the handler uses the host's default pairing flow. Web and
MiniApp hosts have their own Classic applicability.
