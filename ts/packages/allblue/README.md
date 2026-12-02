![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allbluex

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm](https://img.shields.io/npm/v/allbluex?color=0a7ea4)](https://www.npmjs.com/package/allbluex)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Node.js](https://img.shields.io/badge/Node.js-%3E%3D18-339933.svg)](https://nodejs.org/)

> **ALLBlue Marine Codename — The All Blue (Isomorphic Umbrella)**: Where *Flying Fish* (BLE), *Sharktooth* (Bluetooth Classic), *Remora* (USB), and *Electric Eel* (Serial) converge behind one TypeScript & JavaScript entry point across Node.js and modern browsers.

`allbluex` is the isomorphic umbrella SDK for **ALLBlue**. Through `package.json` conditional exports, importing `"allbluex"` resolves automatically to [`@allbluex/node`](https://www.npmjs.com/package/@allbluex/node) (6-platform prebuilt N-API v8 addons + compact OS-native C11 drivers) in Node.js/Electron and [`@allbluex/web`](https://www.npmjs.com/package/@allbluex/web) (lightweight bundled WebAssembly engine `allblue_wasm.wasm` + Web Bluetooth, WebUSB, and Web Serial) in browsers — while exposing one identical `ALLBlue` namespace and `ALLBlueChannel`.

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

> Browser transport support requires a Secure Context (`https://` or `http://localhost`) in Chromium-based browsers; see [`@allbluex/web`](https://www.npmjs.com/package/@allbluex/web) for per-browser details.

---

## Installation

```sh
npm install allbluex
# or
pnpm add allbluex
```

> Need discrete HID reports (`Output`, `Input`, `Feature`) instead of a continuous byte stream? Install the standalone companion package [`@allbluex/hid`](https://www.npmjs.com/package/@allbluex/hid).

---

## Conditional Export Resolution

Mini-program apps use the explicit `allbluex/miniapp` subpath for both ESM and CommonJS. It resolves directly to the pure TypeScript BLE, raw TCP/UDP and Wi-Fi hotspot runtime for WeChat, UniApp, and Taro. [Mini-program guide](https://github.com/fewensa/allblue/tree/main/ts/packages/miniapp)

```mermaid
flowchart LR
    APP["import { ALLBlue } from 'allbluex'"]
    COND{"Exports Condition"}
    NODE["@allbluex/node (node / default)"]
    WEB["@allbluex/web (browser)"]
    CORE["@allbluex/core (Shared Types & Errors)"]
    NAPI["6-OS Prebuilt N-API v8 + liballblue"]
    WASM["Bundled allblue_wasm.wasm + W3C Web APIs"]

    APP -- "./miniapp" --> MINI["@allbluex/miniapp · BLE + TCP/UDP + Wi-Fi hotspot<br/>WeChat / UniApp / Taro"] --> CORE
    NET["@allbluex/net (Dolphin)"] --> NODE
    APP --> COND
    COND -- "node / default" --> NODE
    COND -- "browser" --> WEB
    NODE --> CORE
    WEB --> CORE
    NODE --> NAPI
    WEB --> WASM
```

| Export Condition | Module Format | Resolved Runtime | Exported Surface |
| :--- | :--- | :--- | :--- |
| `"node"` / `"default"` | ESM (`.mjs`) & CJS (`.js`) | [`@allbluex/node`](https://www.npmjs.com/package/@allbluex/node) | `@allbluex/core` + `ALLBlue`, `NodeALLBlueChannel`, `openCustomLoopback` |
| `"browser"` | ESM & CJS | [`@allbluex/web`](https://www.npmjs.com/package/@allbluex/web) | `@allbluex/core` + `ALLBlue`, `WebALLBlueChannel`, `WasmChannelEngine`, `configureWasm`, `loadWasmRuntime`, `resetWasmRuntime`, `WASM_ABI_VERSION` |

---

## Quick Start

### Node.js — Discovery, USB / Serial / Classic / BLE & `await using`

`ALLBlueChannel` implements `AsyncDisposable` (`[Symbol.asyncDispose]()`), closing native handles and cancelling active stream watchers automatically when leaving scope:

```ts
import { ALLBlue } from "allbluex";

// 1. Snapshot attached USB devices matching a predicate filter
const printers = await ALLBlue.devices({
  transport: "usb",
  filter: (d) => d.detail.kind === "usb" && d.detail.vid === 0x0fe6,
});

// 2. Open directly from a discovered device (or pass an explicit Endpoint)
await using ch = await ALLBlue.open(
  printers[0]?.toEndpoint() ?? {
    transport: "usb",
    vid: 0x0fe6,
    pid: 0x811e,
    backend: "auto", // Windows probes usbprint -> winusb -> libusb automatically
  },
);

await ch.clearReadBuffer();
await ch.write(Uint8Array.of(0x10, 0x04, 0x01));
const status = await ch.readExact(1, { timeoutMs: 2_000 });
console.log("Status byte:", status[0]);
```

Live BLE advertisement / hotplug discovery returns a standard WHATWG `ReadableStream<ALLBlueDevice>`. Breaking out of `for await...of` (or aborting `signal`) immediately stops the underlying OS radio scan:

```ts
import { ALLBlue } from "allbluex";

for await (const dev of ALLBlue.discover({
  transport: "ble",
  filter: (d) =>
    d.detail.kind === "ble" &&
    d.detail.connectable &&
    d.detail.rssi > -75 &&
    (d.name?.startsWith("PRT-") ?? false),
})) {
  await using ch = await ALLBlue.open({
    ...dev.toEndpoint(),
    transport: "ble",
    profile: "ivt-ff00",
    writeMode: "ivt-ff03",
  });
  await ch.write(new Uint8Array([0x1b, 0x40]));
  break; // Automatically stops OS BLE scanning
}
```

### Browser — User-Gesture Chooser & Bundler WASM Setup

In browsers, `ALLBlue.open()` reuses already-granted devices (`getDevices()` / `getPorts()`) or invokes the browser's permission chooser (`requestDevice()` / `requestPort()`) when triggered inside a user gesture such as a `click` handler:

```ts
import { ALLBlue, configureWasm } from "allbluex";

// Point bundlers (Vite / Webpack / Rollup) to the bundled WASM state machine
configureWasm(new URL("@allbluex/web/allblue_wasm.wasm", import.meta.url));

document.querySelector("#connect-btn")?.addEventListener("click", async () => {
  await using ch = await ALLBlue.open({
    transport: "ble",
    profile: "ivt-ff00",
    writeMode: "ivt-ff03",
  });
  await ch.write(new TextEncoder().encode("Hello Web Bluetooth\r\n"));
});
```

---

## Broadcast-Tee Dual-Track Streaming

Every `ALLBlueChannel` splits inbound bytes across two isolated tracks so background telemetry/log monitors (`watch()`) and foreground command-response calls (`read()` / `readExact()`) **never steal bytes from one another**:

```mermaid
flowchart LR
    HW["Hardware Endpoint (BLE / Classic / USB / Serial / Net)"]
    TEE(("Broadcast-Tee"))
    TA["Track A: watch() for bytes / watchPackets() for packet boundaries"]
    TB["Track B: RingBuffer -> read() / readExact() / tryRead()"]
    TX["Outbound WriteMode -> default / single-packet / chunked / ivt-ff03 / custom-flow"]

    HW -- "Inbound RX" --> TEE
    TEE --> TA
    TEE --> TB
    TX -- "Framed TX" --> HW
```

```ts
import { ALLBlue } from "allbluex";

await using ch = await ALLBlue.open({
  transport: "serial",
  path: "/dev/ttyUSB0",
  baudRate: 115_200,
  flowControl: "rts-cts",
});

// Track A: Non-destructive push wire-tap (ReadableStream<Uint8Array>)
const tapAbort = new AbortController();
const tapTask = (async () => {
  for await (const frame of ch.watch({ signal: tapAbort.signal, queueCapacity: 65_536 })) {
    console.log("Wire-tap observed:", frame.byteLength, "bytes");
  }
})();

// Track B: Pull ring buffer — clearReadBuffer() & readExact() leave Track A untouched
await ch.clearReadBuffer();
await ch.write(Uint8Array.of(0x02, 0x56, 0x45, 0x52, 0x03));
const reply = await ch.readExact(8, { timeoutMs: 1_500 });

tapAbort.abort();
await tapTask.catch(() => {});
```

---

## Outbound `WriteMode` & Custom Flow Control

| `WriteMode` | Code | Behavior |
| :--- | :---: | :--- |
| `"default"` | `0` | Transport optimal default (`"ivt-ff03"` when `FF03` exists on `ivt-ff00`, otherwise `"chunked"`) |
| `"single-packet"` | `1` | Sends payload in a single PDU; throws `PacketTooBigError` if `data.byteLength > ch.maxPacketSize` |
| `"chunked"` | `2` | Slices large buffers to dynamic `maxPacketSize` (or `overrideChunkSize`) with OS write-queue backpressure |
| `"ivt-ff03"` | `3` | Hardware credit + dynamic MTU negotiation on `FF03` (auto-falls back to `"chunked"` if `FF03` is absent) |
| `"custom-flow"` | `1000` | User-supplied `CustomFlowConfig` parser updating credits and MTU synchronously per flow notification |

```ts
import { ALLBlue, type CustomFlowConfig } from "allbluex";

const vendorFlow: CustomFlowConfig = {
  initialCredits: 6,
  initialMtu: 180,
  parsePacket(packet) {
    if (packet.byteLength >= 4 && packet[0] === 0xa5) {
      return {
        creditDelta: packet[1],
        newMtu: packet[2] | (packet[3] << 8),
      };
    }
    return {};
  },
};

await using ch = await ALLBlue.open({
  transport: "ble",
  deviceId: "DC:0D:30:11:22:33",
  profile: "custom",
  serviceUuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
  writeUuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
  notifyUuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e",
  flowUuid: "6e400004-b5a3-f393-e0a9-e50e24dcca9e",
  writeMode: "custom-flow",
  customFlow: vendorFlow,
});

await ch.write(new Uint8Array(64 * 1024), { mode: "custom-flow" });
```

---

## The `@allbluex/*` Package Family

| Package | Marine Role | When to Install Directly |
| :--- | :--- | :--- |
| [`allbluex`](https://www.npmjs.com/package/allbluex) | **The All Blue** *(Umbrella)* | Isomorphic apps & SDKs running across Node.js, Electron, and browsers |
| [`@allbluex/core`](https://www.npmjs.com/package/@allbluex/core) | **Ocean Chart** *(Contracts)* | Zero-dependency protocol parsers & libraries typing against `ALLBlueChannel` |
| [`@allbluex/node`](https://www.npmjs.com/package/@allbluex/node) | **Deep-Water Cruiser** *(Node N-API)* | Server, CLI, kiosk, or Electron main-process apps that do not need browser bundles |
| [`@allbluex/web`](https://www.npmjs.com/package/@allbluex/web) | **Surface Current** *(Browser WASM)* | Pure frontend SPAs/PWAs targeting Web Bluetooth, WebUSB, and Web Serial |
| [`@allbluex/net`](https://www.npmjs.com/package/@allbluex/net) | **Dolphin** | Node.js TCP/UDP, discovery and Wi-Fi hotspot association |
| [`@allbluex/miniapp`](https://www.npmjs.com/package/@allbluex/miniapp) | **Mini-program transport** | WeChat, UniApp, and Taro apps using host BLE, raw TCP/UDP and Wi-Fi hotspot APIs |
| [`@allbluex/hid`](https://www.npmjs.com/package/@allbluex/hid) | **Anglerfish** *(Discrete HID)* | Standalone Output / Input / Feature report I/O for Node.js N-API and Browser WebHID |

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
