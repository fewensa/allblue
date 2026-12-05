![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue TypeScript & JavaScript SDK (`ts/`)

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm: allbluex](https://img.shields.io/npm/v/allbluex?label=allbluex&color=0a7ea4)](https://www.npmjs.com/package/allbluex)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Node.js](https://img.shields.io/badge/Node.js-%3E%3D18-339933.svg)](https://nodejs.org/)

> **TypeScript & JavaScript runtimes**: Unified hardware byte-stream (`BLE`, `Bluetooth Classic`, `USB`, `Serial`, `Net`) and standalone discrete `HID` SDKs across Node.js, Electron, W3C browsers, and mini-programs.

`ts/` is the `pnpm` workspace housing all six publishable `npmjs.com` packages of the **ALLBlue** ecosystem — combining 6-platform prebuilt Node-API v8 addons (`@allbluex/node` & `@allbluex/hid`) with a lightweight bundled WebAssembly browser core (`@allbluex/web`) behind one shared TypeScript contract (`@allbluex/core`) and isomorphic umbrella entry (`allbluex`).

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux | Web | MiniApp |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | ✅ | ✅ | — | — |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | ✅ | — | — | — | — |
| **USB** *(Bulk / Vendor / Printer / WebUSB)* | ✅ | ✅ | ✅ | ✅ | — |
| **Serial** *(UART / USB-Serial / Web Serial)* | ✅ | ✅ | ✅ | ✅ | — |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | — | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | — | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ | — | ✅ |
| **HID** *(Standalone `allblue-hid` / WebHID)* | ✅ | ✅ | ✅ | ✅ | — |

MiniApp network discovery supports UDP probes and TCP candidates. MiniApp Wi-Fi scans require an Android host. Browser hardware access depends on the APIs exposed by the browser. HID report I/O uses the standalone companion.

---

## Workspace Package Map

| Directory | npm Package | Marine Codename | Runtime & Role |
| :--- | :--- | :--- | :--- |
| [`packages/allblue`](./packages/allblue/README.md) | [`allbluex`](https://www.npmjs.com/package/allbluex) | **The All Blue** *(Umbrella)* | Conditional exports routing `"node"` / `"default"` -> `@allbluex/node` and `"browser"` -> `@allbluex/web` |
| [`packages/core`](./packages/core/README.md) | [`@allbluex/core`](https://www.npmjs.com/package/@allbluex/core) | **Ocean Chart** *(Contracts)* | Zero-dependency dual ESM + CJS interfaces (`ALLBlueChannel`, `Endpoint`, `ALLBlueDevice`, `ALLBlueError`) |
| [`packages/node`](./packages/node/README.md) | [`@allbluex/node`](https://www.npmjs.com/package/@allbluex/node) | **Deep-Water Cruiser** *(Node)* | Prebuilt 6-OS N-API v8 addon (`allblue_node.node`) + SHA-256 verified `liballblue` resolver |
| [`packages/web`](./packages/web/README.md) | [`@allbluex/web`](https://www.npmjs.com/package/@allbluex/web) | **Surface Current** *(Browser)* | Bundled `allblue_wasm.wasm` (`WasmChannelEngine`) + Web Bluetooth, WebUSB, and Web Serial |
| [`packages/net`](./packages/net/README.md) | [`@allbluex/net`](https://www.npmjs.com/package/@allbluex/net) | **Dolphin** | Native TCP/UDP, UDP/mDNS discovery and Wi-Fi hotspot association via Node.js. |
| [`packages/miniapp`](./packages/miniapp/README.md) | [`@allbluex/miniapp`](https://www.npmjs.com/package/@allbluex/miniapp) | Mini-program BLE, raw TCP/UDP and Wi-Fi hotspot | WeChat, UniApp, and Taro host APIs, also exported by `allbluex/miniapp` |
| [`packages/hid`](./packages/hid/README.md) | [`@allbluex/hid`](https://www.npmjs.com/package/@allbluex/hid) | **Anglerfish** *(Discrete HID)* | Standalone Output / Input / Feature report SDK for Node N-API v8 and Browser `navigator.hid` |

```mermaid
flowchart TD
    UMB["allbluex (packages/allblue)"]
    NODE["@allbluex/node (packages/node)"]
    WEB["@allbluex/web (packages/web)"]
    CORE["@allbluex/core (packages/core)"]
    HID["@allbluex/hid (packages/hid · Zero Core Coupling)"]
    FFI["liballblue (C11 ABI v1 · BLE / Classic / USB / Serial / Net)"]
    WASM["Bundled allblue_wasm.wasm + Web Bluetooth / WebUSB / Web Serial"]
    HIDLIB["liballblue_hid (C11 ABI v1) / Browser WebHID"]

    UMB -- "node / default" --> NODE
    UMB -- "browser" --> WEB
    UMB -- "./miniapp" --> MINI["@allbluex/miniapp · WeChat / UniApp / Taro<br/>BLE + raw TCP/UDP + Wi-Fi hotspot"]
    MINI --> CORE
    NODE --> CORE
    WEB --> CORE
    NET["@allbluex/net"] --> NODE
    NODE --> FFI
    FFI --> DOLPHIN["allblue-net (Dolphin) · TCP/UDP, discovery, hotspot"]
    DOLPHIN --> TEE["Native broadcast-tee: watch bytes / watch_packets boundaries"]
    WEB --> WASM
    HID --> HIDLIB
```

---

## Installation

```sh
# Isomorphic byte-stream umbrella (Node.js + Browser)
npm install allbluex

# Standalone discrete HID report companion (Node.js + Browser WebHID)
npm install @allbluex/hid
```

---

## Transport Capabilities

Web and MiniApp inspect their host APIs without requesting permission. Node queries the loaded native library synchronously. Await `loadNative()` first if Node has no local library or verified cache yet. Older native libraries report an empty set.

```typescript
import { supportedTransports, supportsTransport } from "allbluex";

const available = supportedTransports();
const showUsb = supportsTransport("usb");
```

## Quick Start

### 1. Byte-Stream I/O (`allbluex` — Node.js & Browser)

Every `ALLBlueChannel` implements `AsyncDisposable` (`await using`) and splits inbound hardware data through a **Broadcast-Tee** so background `watch()` (`ReadableStream<Uint8Array>`) wire-taps and foreground `read()` / `readExact()` calls never steal bytes from one another:

```ts
import { ALLBlue } from "allbluex";

// Snapshot attached USB devices matching a predicate filter
const usbDevices = await ALLBlue.devices({
  transport: "usb",
  filter: (d) => d.detail.kind === "usb" && d.detail.vid === 0x0fe6,
});

await using ch = await ALLBlue.open(
  usbDevices[0]?.toEndpoint() ?? {
    transport: "usb",
    vid: 0x0fe6,
    pid: 0x811e,
    backend: "auto",
  },
);

// Track A: Non-destructive push stream (never consumes Track B ring-buffer bytes)
const tap = ch.watch().getReader();

// Track B: Deterministic request-response framing
await ch.clearReadBuffer();
await ch.write(Uint8Array.of(0x10, 0x04, 0x01));
const ack = await ch.readExact(1, { timeoutMs: 2_000 });

await tap.cancel();
```

### 2. BLE Credit Flow Control & Browser Bundler WASM Configuration

```ts
import { ALLBlue, configureWasm } from "allbluex";

// In browser apps (Vite / Webpack / Rollup), register the bundled WASM module
configureWasm(new URL("@allbluex/web/allblue_wasm.wasm", import.meta.url));

// Inside a user-gesture handler in browsers (or anywhere in Node.js):
async function printOverBle(payload: Uint8Array) {
  await using ch = await ALLBlue.open({
    transport: "ble",
    profile: "ivt-ff00",
    writeMode: "ivt-ff03", // Automatic FF03 credit + dynamic MTU negotiation
  });
  await ch.write(payload);
}
```

### 3. Discrete HID Reports (`@allbluex/hid`)

```ts
import { ALLBlueHidDevice } from "@allbluex/hid";

const list = await ALLBlueHidDevice.devices(
  (info) => info.vid === 0x1209 && info.usagePage === 0xff00,
);

await using hid = await ALLBlueHidDevice.open(list[0]);
await hid.sendFeatureReport(0x02, Uint8Array.of(0x01, 0x64, 0x00));
await hid.clearReadBuffer();
await hid.writeOutputReport(0x01, Uint8Array.of(0xa0, 0x01, 0x02, 0x03));
const { reportId, data } = await hid.readInputReport(64, { timeoutMs: 2_000 });
```

---

## Supported Transports & Host Backends

| Transport | Windows (`@allbluex/node`) | macOS (`@allbluex/node`) | Linux (`@allbluex/node`) | Browser (`@allbluex/web` / `hid`) |
| :--- | :---: | :---: | :---: | :---: |
| **BLE** *(Flying Fish)* | WinRT `GattSession` | CoreBluetooth GCD | BlueZ D-Bus + Socket | Web Bluetooth |
| **Bluetooth Classic** *(Sharktooth)* | Winsock RFCOMM | `IOBluetooth` / MFi EA | BlueZ `Profile1` / RFCOMM | — |
| **USB** *(Remora)* | `UsbPrint` + `WinUSB` + `libusb` | `IOKit` + `libusb` | `usbfs` + `libusb` | WebUSB |
| **Serial** *(Electric Eel)* | Win32 Overlapped `COM` | POSIX `termios` | POSIX `termios2` | Web Serial |
| **Net** *(Dolphin)* | Winsock | BSD sockets | Linux sockets | — |
| **HID** *(Anglerfish · `@allbluex/hid`)* | Win32 `HidD` + BT | `IOHIDManager` | `hidraw` / `uhid` | WebHID |

Node, Web and MiniApp can also open a caller-managed connection using
`await ALLBlue.open({ transport: "custom", driver })`. The driver supplies I/O
and receives an attachment-specific sink for inbound data and terminal events.
Choose `framing: "datagram"` for whole datagrams through reads, writes and packet
watchers. A custom GATT driver exposes the same typed BLE capability as a
host-managed connection. Close detaches a borrowed driver. Transferred
ownership starts at attach and closes the driver after detaching, including
if open fails or expires.

All three runtimes expose `disconnectReason`, `writeReport()` and `cancelWrites()`.
Node reports the native backend's available submission and confirmation data.
WebUSB uses the host's confirmed byte count. Web Bluetooth reports peer
acknowledgement when it uses the host's acknowledged write method. MiniApp
BLE, TCP and UDP report acceptance observed through their host methods.
Web and MiniApp host writes have no separate submission event in these paths.
They retain confirmed progress and prevent the unsent suffix from being
submitted after cancellation.

---

## Workspace Development & Verification

From `/ts` inside an ALLBlue monorepo checkout (`Node.js >= 18`, `pnpm >= 10`):

```sh
pnpm install --frozen-lockfile

# Build all workspace packages (compiles native libraries locally when ALLBLUE_BUILD_FROM_SOURCE=1)
ALLBLUE_BUILD_FROM_SOURCE=1 pnpm build

# Strict TypeScript type-checking across Node and DOM tsconfig targets
pnpm typecheck

# Run hardware-free loopback, WASM engine, WebHID, resolver, and prebuild tests
ALLBLUE_BUILD_FROM_SOURCE=1 pnpm test
```

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md) for Cargo feature selection, archive sizes, and the transport query.
