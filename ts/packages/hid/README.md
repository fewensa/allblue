![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/hid

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm](https://img.shields.io/npm/v/@allbluex/hid?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/hid)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Node & WebHID](https://img.shields.io/badge/Runtime-Node%20N--API%20v8%20%7C%20Browser%20WebHID-0969da.svg)](https://www.npmjs.com/package/@allbluex/hid)

> **ALLBlue Marine Codename — Anglerfish (Standalone Discrete HID Companion)**: Flashes framed `[Report ID + Payload]` packets across USB HID, Bluetooth HID, and Browser `WebHID` without ever mixing discrete reports into byte-stream ring buffers.

`@allbluex/hid` is the standalone Human Interface Device (HID) package in the **ALLBlue** family, built for barcode scanners, FIDO/security tokens, industrial pendants, POS peripherals, and custom `0xFF00` vendor HID interfaces. It has **zero dependency on `@allbluex/core`**, preserving strict discrete report boundaries across **Node.js >= 18 / Electron** (6-platform prebuilt N-API v8 addons + compact `liballblue_hid`) and **Chromium Browsers** (`navigator.hid` WebHID).

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: |
| **HID** *(Discrete HID reports / WebHID)* | ✅ | ✅ | ✅ | ✅ |

> Browser `WebHID` (`navigator.hid`) is supported in desktop Chromium browsers (Chrome, Edge, Opera) over a Secure Context (`https://` or `http://localhost`).

---

## Installation

```sh
npm install @allbluex/hid
# or
pnpm add @allbluex/hid
```

---

## Conditional Exports: Node.js N-API vs Browser WebHID

```mermaid
flowchart LR
    IMP["import { ALLBlueHidDevice } from '@allbluex/hid'"]
    COND{"Exports Condition"}
    NODE["Node.js / Electron (node / default)"]
    WEB["Browser / '@allbluex/hid/web' (browser)"]
    OS["Win32 HidD · macOS IOHIDManager · Linux hidraw"]
    WHID["W3C WebHID (navigator.hid)"]

    IMP --> COND
    COND -- "node / default" --> NODE --> OS
    COND -- "browser or ./web" --> WEB --> WHID
```

| Import Specifier / Condition | Underlying Engine | Bundled / Resolved Assets |
| :--- | :--- | :--- |
| `"@allbluex/hid"` (`"node"` / `"default"`) | Native C11 N-API v8 (`allblue_hid_node.node`) | Prebuilds for `linux-x64`, `linux-arm64`, `darwin-arm64`, `darwin-x64`, `win32-x64`, `win32-arm64` + SHA-256 verified `liballblue_hid` |
| `"@allbluex/hid"` (`"browser"`) or `"@allbluex/hid/web"` | Pure W3C `navigator.hid` | Zero native binaries, zero WASM overhead, zero Node polyfills |

In Node.js, `liballblue_hid` uses the same 4-step SHA-256 verified resolver and environment overrides as `@allbluex/node` (`ALLBLUE_LIB_DIR`, `ALLBLUE_BUILD_FROM_SOURCE=1`, `ALLBLUE_CACHE_DIR`, `ALLBLUE_MIRROR_URL`, `ALLBLUE_OFFLINE=1`).

---

## Explicit `reportId` (`0x00..=0xFF`) Normalization

Traditional OS HID APIs disagree on whether callers must prepend a leading `0x00` byte for unnumbered reports or strip `reportId` from returned Feature buffers. `@allbluex/hid` enforces one uniform rule across Windows, macOS, Linux, and WebHID:

- **Always pass `reportId` (`0..255`) separately from `payload: Uint8Array`**.
- Pass `reportId = 0x00` when the device's HID Report Descriptor does not declare numbered Report IDs; pass `0x01..0xFF` when numbered Report IDs are used.
- `payload` (on write/send) and `report.data` / `Uint8Array` (on read/get) **always contain pure report payload bytes** without a redundant Report ID prefix byte.

---

## `ALLBlueHidDevice` API & Broadcast-Tee Report Queues

Like `ALLBlueChannel`, `ALLBlueHidDevice` implements `AsyncDisposable` (`await using`) and splits inbound Input Reports through a **discrete Broadcast-Tee** so `watchInputReports()` (Track A) never steals reports from `readInputReport()` (Track B, 256-report queue):

| Member | Signature | Description |
| :--- | :--- | :--- |
| `devices` | `ALLBlueHidDevice.devices(filterOrOptions?) => Promise<ALLBlueHidInfo[]>` | Snapshot attached (Node) or granted (WebHID) HID interfaces matching an optional `HidDeviceFilter` |
| `discover` | `ALLBlueHidDevice.discover(filterOrOptions?) => ReadableStream<ALLBlueHidInfo>` | Live arrival stream + initial snapshot; cancelling stops native hotplug monitoring |
| `open` | `ALLBlueHidDevice.open(target, options?) => Promise<ALLBlueHidDevice>` | Opens an `ALLBlueHidInfo` or path/id string (invokes `navigator.hid.requestDevice` in browsers if needed) |
| `writeOutputReport` | `hid.writeOutputReport(reportId, payload, options?) => Promise<number>` | Sends an Output Report (`0x00..=0xFF`) and resolves with bytes written |
| `readInputReport` | `hid.readInputReport(maxBytes?, options?) => Promise<HidInputReport>` | Pulls the next `{ reportId, data }` from Track B (default `maxBytes = 64`, `timeoutMs = 5000`) |
| `clearReadBuffer` | `hid.clearReadBuffer() => Promise<void>` | Clears buffered Track B Input Reports without affecting `watchInputReports()` |
| `sendFeatureReport` | `hid.sendFeatureReport(reportId, payload, options?) => Promise<void>` | Sends a Feature Report (`SET_REPORT` / `HidD_SetFeature` / `HIDIOCSFEATURE`) |
| `getFeatureReport` | `hid.getFeatureReport(reportId, maxLength?, options?) => Promise<Uint8Array>` | Reads a normalized Feature Report payload (default `maxLength = 64`) |
| `watchInputReports` | `hid.watchInputReports(options?) => ReadableStream<HidInputReport>` | Non-destructive Track A `ReadableStream<{ reportId, data }>` |
| `close` | `hid.close() => Promise<void>` / `[Symbol.asyncDispose]()` | Closes the OS handle or `HIDDevice` and terminates active watchers |

### `ALLBlueHidInfo` & Filter Types

```ts
export type HidBusType = "unknown" | "usb" | "bluetooth" | "ble-hogp";

export interface ALLBlueHidInfo {
  readonly id: string;
  readonly path: string;
  readonly vid: number;
  readonly pid: number;
  readonly releaseNumber: number;
  readonly usagePage: number;
  readonly usage: number;
  readonly busType: HidBusType;
  readonly serialNumber: string | null;
  readonly manufacturer: string | null;
  readonly product: string | null;
  readonly maxInputReportLen: number;
  readonly maxOutputReportLen: number;
  readonly maxFeatureReportLen: number;
}

export type HidDeviceFilter = (info: ALLBlueHidInfo) => boolean;
```

---

## Usage Examples

### Node.js — Vendor HID Discovery, Feature & Output/Input Reports

```ts
import { ALLBlueHidDevice } from "@allbluex/hid";

// 1. Filter by VID and vendor-defined Usage Page (0xFF00)
const devices = await ALLBlueHidDevice.devices(
  (d) => d.vid === 0x1209 && d.usagePage === 0xff00,
);

await using hid = await ALLBlueHidDevice.open(devices[0]);

// 2. Track A background Input Report observer (never steals from readInputReport)
const abort = new AbortController();
const monitor = (async () => {
  for await (const report of hid.watchInputReports({ signal: abort.signal })) {
    console.log(`Observed report #0x${report.reportId.toString(16)}:`, report.data);
  }
})();

// 3. Feature report configuration (Report ID 0x02)
await hid.sendFeatureReport(0x02, Uint8Array.of(0x01, 0x64, 0x00));
const featureCfg = await hid.getFeatureReport(0x02, 64);

// 4. Deterministic Track B request-response (Report ID 0x01)
await hid.clearReadBuffer();
await hid.writeOutputReport(0x01, Uint8Array.of(0xa0, 0x01, 0x02, 0x03));
const { reportId, data } = await hid.readInputReport(64, { timeoutMs: 2_000 });

abort.abort();
await monitor.catch(() => {});
```

### Browser WebHID — User-Gesture Device Chooser

When `ALLBlueHidDevice.open()` cannot find an already-granted `HIDDevice`, it calls `navigator.hid.requestDevice({ filters })` using `options.filters` (must run inside a user gesture such as `click`):

```ts
import { ALLBlueHidDevice } from "@allbluex/hid";

document.querySelector("#connect-hid")?.addEventListener("click", async () => {
  await using hid = await ALLBlueHidDevice.open("vendor-token", {
    filters: [{ vendorId: 0x1209, usagePage: 0xff00 }],
  });

  await hid.writeOutputReport(0x00, Uint8Array.of(0x11, 0x22)); // Unnumbered report (0x00)
  const reply = await hid.readInputReport(64, { timeoutMs: 3_000 });
  console.log("WebHID input:", reply.reportId, reply.data);
});
```

### Typed Errors & Headless Loopback

All failures throw subclasses of `ALLBlueHidError` (`status` `-1`..`-10`): `HidInvalidArgumentError`, `HidNotFoundError`, `HidPermissionError`, `HidTimeoutError`, `HidDisconnectedError`, `HidPacketTooBigError`, `HidUnsupportedError`, `HidBusyError`, `HidIoError`, and `HidInternalError`. In Node.js tests, call `openCustomHidLoopback()` (or `ALLBlueHidDevice.openCustomLoopback()`) to test discrete report flows without physical hardware.

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Bounded open and discovery state

Use `ALLBlueHidDevice.open(info, { retry, signal })` with
`retry: { maxAttempts: 2, delayMs: 100, timeoutMs: 2000 }`.
Node uses the standalone native deadline. WebHID starts its chooser from
the user action, then retries eligible acquisition failures on the
chosen collection. Omitting retry makes one attempt.

`ALLBlueHidDevice.isDiscovering()` reads current discovery activity.
`watchDiscoveryState()` delivers the current state and subsequent changes.
WebHID tracks arrival listeners and interactive discovery choosers separately
from passive device listing. Node tracks shared native monitor leases.
