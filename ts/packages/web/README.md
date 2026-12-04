![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/web

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm](https://img.shields.io/npm/v/@allbluex/web?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/web)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![WASM Core](https://img.shields.io/badge/WASM-Bundled%20Engine-654ff0.svg)](https://www.npmjs.com/package/@allbluex/web)

> **ALLBlue Marine Codename — Surface Current (W3C Browser Runtime)**: Brings *Flying Fish* (Web Bluetooth), *Remora* (WebUSB), and *Electric Eel* (Web Serial) to browser apps with the exact same Broadcast-Tee ring buffer and `ivt-ff03` credit flow control via a lightweight bundled WebAssembly state machine (`allblue_wasm.wasm`).

`@allbluex/web` is the pure browser transport package for **ALLBlue**. It ships clean ESM and CommonJS modules with **zero Node.js polyfills**, pairing browser hardware APIs (`navigator.bluetooth`, `navigator.usb`, `navigator.serial`) with `allblue_wasm.wasm` (`WasmChannelEngine`) so web applications get byte-for-byte identical Broadcast-Tee streaming, `readExact` framing, and BLE credit negotiation as native desktop/mobile SDKs.

---

## Platform & Capability Support

| Capability | Chrome / Edge (desktop) | Opera (desktop) | Chrome (Android) | Safari / Firefox |
| :--- | :---: | :---: | :---: | :---: |
| Web Bluetooth (GATT Central) | ✅ | ✅ | ✅ | — |
| WebUSB | ✅ | ✅ | ✅ | — |
| Web Serial | ✅ | ✅ | — | — |

> Hardware transports require a **Secure Context** (`https://` or `http://localhost`). `transport: "classic"` (RFCOMM) and unavailable browser hardware APIs throw a typed `UnsupportedError`.

---

## Installation

```sh
npm install @allbluex/web
# or
pnpm add @allbluex/web
```

> Need a single isomorphic import across Node.js and browsers? Install [`allbluex`](https://www.npmjs.com/package/allbluex). Need browser `navigator.hid` discrete reports? Install [`@allbluex/hid`](https://www.npmjs.com/package/@allbluex/hid).

---

## Browser Architecture

```mermaid
flowchart LR
    UI["Browser App (HTTPS / localhost)"]
    CH["WebALLBlueChannel (ALLBlueChannel)"]
    WASM["WasmChannelEngine (Bundled allblue_wasm.wasm)"]
    BLE["Web Bluetooth (navigator.bluetooth)"]
    USB["WebUSB (navigator.usb)"]
    SER["Web Serial (navigator.serial)"]

    UI --> CH <--> WASM
    CH --> BLE & USB & SER
```

---

## Bundler-Friendly WASM Loading (`configureWasm`)

`@allbluex/web` exposes its lightweight bundled WebAssembly state machine via the subpath export `"@allbluex/web/allblue_wasm.wasm"`. By default, `loadWasmRuntime()` fetches `"/allblue_wasm.wasm"` (or reads `globalThis.__ALLBLUE_WASM_SOURCE__`), using `WebAssembly.instantiateStreaming` with automatic `ArrayBuffer` fallback when a dev server omits `application/wasm`.

Call `configureWasm(source)` once at startup with any `WasmSource` (`URL | string | Response | BufferSource | WebAssembly.Module | (() => Promise<...>)`):

```ts
import { ALLBlue, configureWasm } from "@allbluex/web";

// Vite, Webpack 5, Rollup, Parcel, Rspack: emit & resolve hashed asset URL automatically
configureWasm(new URL("@allbluex/web/allblue_wasm.wasm", import.meta.url));

// Optional: eagerly instantiate before the first user click
// await loadWasmRuntime();
```

---

## User-Gesture Chooser Rules (`click` Handlers vs Granted Devices)

Browsers enforce **transient user activation** when opening a permission chooser (`bluetooth.requestDevice`, `usb.requestDevice`, `serial.requestPort`):

Call `requestAccess(AccessRequest.select(template))` directly from the click handler so the chooser starts while the browser still grants user activation. A successful result carries the selected USB device, Bluetooth device, or serial port. Preserve the resolved endpoint for a silent reconnect. Anonymous USB device IDs and Web Serial paths belong to the current page lifetime.

```ts
import { ALLBlue, AccessRequest } from "@allbluex/web";

document.querySelector("#pair-usb")?.addEventListener("click", async () => {
  const access = await ALLBlue.requestAccess(AccessRequest.select({
    transport: "usb", vid: 0x0fe6, pid: 0x811e,
  }));
  if (access.status !== "ready") return;
  await using channel = await ALLBlue.open(access.endpoint, { interactive: false });
  await channel.write(Uint8Array.of(0x10, 0x04, 0x01));
});
```

`devices()`, `accessStatus(request)`, and default opens are passive. An ambiguous model needs selection. An exact endpoint that disappears cannot reconnect to a different unit. First-time selection needs HTTPS (or localhost), a browser implementing the transport, and an embedding permissions policy that allows it. A chooser dismissal returns `cancelled`; a policy or activation refusal returns `denied` when the browser reports a security error.

---

## BLE GATT `optionalServices` & `ivt-ff03` Credit Flow in Browsers

Web Bluetooth forbids accessing any GATT service UUID that was not declared in `filters` or `optionalServices` during `requestDevice()`. `@allbluex/web` handles this automatically:

- **Automatic `optionalServices` population**: Includes `IVT_SERVICE_UUID` (`0000ff00-...`), `FSC_SERVICE_UUID` (`49535343-...`), and any custom `endpoint.serviceUuid` (accepting 4-hex short forms like `"ff00"`, `"0xff00"`, or full 128-bit UUIDs).
- **Strict CCCD activation order**: When a flow-control characteristic (`FF03` or custom `flowUuid`) is present, `@allbluex/web` subscribes to `flowChar.startNotifications()` **strictly before** `notifyChar.startNotifications()`, ensuring the peripheral's initial credit and `[0x02, mtu_lo, mtu_hi]` MTU announcement are captured by `WasmChannelEngine`.
- **Automatic `Chunked` fallback**: If a peripheral exposes service `FF00` (`FF01` + `FF02`) without `FF03`, `"ivt-ff03"` gracefully falls back to `"chunked"` mode instead of stalling on zero credits.

```ts
import { ALLBlue } from "@allbluex/web";

document.querySelector("#print-ble")?.addEventListener("click", async () => {
  await using ch = await ALLBlue.open({
    transport: "ble",
    profile: "ivt-ff00",
    writeMode: "ivt-ff03",
  }, { interactive: true });

  // Track A wire-tap runs concurrently without stealing bytes from readExact()
  const reader = ch.watch().getReader();

  await ch.clearReadBuffer();
  await ch.write(new Uint8Array([0x1b, 0x40]));
  const ack = await ch.readExact(4, { timeoutMs: 3_000 });

  await reader.cancel();
});
```

### Web Serial Example

```ts
import { ALLBlue } from "@allbluex/web";

document.querySelector("#open-serial")?.addEventListener("click", async () => {
  await using port = await ALLBlue.open({
    transport: "serial",
    vid: 0x0403, // Optional USB VID filter for navigator.serial.requestPort()
    baudRate: 115_200,
    dataBits: 8,
    parity: "none",
    stopBits: 1,
    flowControl: "rts-cts", // Maps to Web Serial { flowControl: "hardware" }
  }, { interactive: true });

  await port.write(new TextEncoder().encode("AT+VER?\r\n"));
  const line = await port.read(128, { timeoutMs: 1_500 });
  console.log(new TextDecoder().decode(line));
});
```

### Receive buffering

For Web Bluetooth, Web Serial, and streaming WebUSB, `ringCapacity` caps the independent pull buffer. Byte watchers use their own `queueCapacity` in bytes (64 KiB by default). A full buffer drops its oldest bytes, so an idle pull buffer or slow watcher leaves other watchers running. `clearReadBuffer()` clears only the pull buffer. On disconnect, a watcher can drain its remaining bytes before the stream ends. The chunks from `watch()` contain an ordered byte stream and can combine or split host deliveries. Use `watchPackets()` when you need the original packet boundaries.

---

## Exported API Summary

`@allbluex/web` re-exports all contracts and error classes from [`@allbluex/core`](https://www.npmjs.com/package/@allbluex/core), plus:

- **Entry & Channel**: `ALLBlue`, `WebALLBlueChannel` (`WebALLBlueChannel.create(adapter, options?)`), `WebTransportAdapter`, `WebTransportCallbacks`
- **WASM Engine & Loader**: `configureWasm`, `loadWasmRuntime`, `resetWasmRuntime`, `WasmChannelEngine`, `WASM_ABI_VERSION`, `WasmSource`, `WasmRuntime`, `WasmExports`, `WasmWriteStep`
- **BLE Profile UUID Constants**: `IVT_SERVICE_UUID`, `IVT_NOTIFY_UUID`, `IVT_WRITE_UUID`, `IVT_FLOW_UUID`, `FSC_SERVICE_UUID`, `FSC_WRITE_UUID`, `FSC_NOTIFY_UUID`, `FSC_COMBINED_UUID`

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

## BLE adapter and advertisements

Use `await ALLBlue.ble.adapterState()` and `ALLBlue.ble.watchAdapterState()` to observe explicit permission denial. Cancel the reader when finished. Web Bluetooth exposes adapter availability independently of power, so power is `unknown` when the API is present. A missing Bluetooth API reports `unsupported`. [Web Bluetooth specification](https://webbluetoothcg.github.io/web-bluetooth/#privacy)

`ALLBlue.devices({ transport: "ble" })` lists granted devices by opaque ID and display name. During discovery, browsers that support advertisement watching can also supply `detail.localName`, `serviceData`, `manufacturerData` and `txPowerDbm`. The browser's manufacturer map contains at most one entry per company ID. Physical addresses are unavailable. Open the selected device with `ALLBlue.open(device.toEndpoint())`.

### Bounded open retry

```ts
const channel = await ALLBlue.open(endpoint, {
  interactive: true,
  retry: { maxAttempts: 2, delayMs: 300, timeoutMs: 8000 },
});
try {
  await channel.write(bytes);
} finally {
  await channel.close();
}
```

The timeout includes device selection. All attempts reuse the selected object.
Web retries an explicit busy or timeout error from native acquisition. Ambiguous
network errors can indicate a detached device and end the operation. Without a
retry policy the SDK makes one attempt. A cancelled acquisition keeps the target
reserved until the browser finishes and the SDK releases any late handle.

Open a BLE endpoint with ordered `profileCandidates` to resolve writable and notifying characteristics by exact UUID, canonical prefix, or glob. Exact candidate services are added to the chooser request. A prefix or glob can only search services already granted to the site. Supply concrete UUIDs in `optionalServices` when requesting the device, including any status service you intend to read.

```ts
import { ALLBlue, BleUuidMatch } from "@allbluex/web";

await using channel = await ALLBlue.open({
  transport: "ble",
  optionalServices: ["fff0", "180f"],
  profileCandidates: [{
    service: BleUuidMatch.prefix("0000fff0"),
    write: BleUuidMatch.exact("fff1"),
    notify: BleUuidMatch.exact("fff2"),
  }],
  interChunkDelayMs: 8,
}, { interactive: true });
const resolved = await channel.profileInfo();
const status = await channel.readCharacteristic("2a19", { serviceUuid: "180f", timeoutMs: 2000 });
```

The browser's GATT API returns a value for each active read. Omitting the service requires a unique characteristic across granted services. Web Bluetooth exposes neither ATT MTU negotiation nor a write-payload-limit event. The platform controls MTU, `mtu()` reports the effective chunk limit and any IVT peer announcement, and `watchMtu()` raises `UnsupportedError`. A `writeStallTimeoutMs` bounds credit waits. Setting `ivtFallbackOnCreditTimeout` resumes the unsent suffix in chunked mode. [Web Bluetooth GATT server interface](https://webbluetoothcg.github.io/web-bluetooth/#bluetoothremotegattserver)

### Observe browser discovery

```ts
const state = ALLBlue.watchDiscoveryState("usb").getReader();
const results = ALLBlue.discover({ transport: "usb" }).getReader();
try {
  const current = await state.read();
  const nextDevice = await results.read();
} finally {
  await results.cancel();
  await state.cancel();
}
```

USB and serial subscribers share arrival listeners. Granted BLE devices share an advertisement watch when the browser provides one. Activity starts when the host accepts the watch. A passive snapshot leaves activity unchanged. From a click handler, an interactive discovery of one concrete transport can run a chooser and finish after delivering the selected device.
