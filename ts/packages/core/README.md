![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/core

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm](https://img.shields.io/npm/v/@allbluex/core?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/core)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Dependencies](https://img.shields.io/badge/dependencies-0-2ea44f.svg)](https://www.npmjs.com/package/@allbluex/core)

> **ALLBlue Marine Codename — Ocean Chart (Zero-Dependency Contracts)**: Pure ESM + CommonJS TypeScript interfaces, endpoint discriminated unions, flow-control descriptors, and typed `ALLBlueError` classes shared across all five seas.

`@allbluex/core` is the runtime-agnostic contract package for the **ALLBlue** TypeScript ecosystem. It ships dual ESM (`.mjs` / `.d.mts`) and CommonJS (`.js` / `.d.ts`) builds with **zero runtime dependencies**, zero native binaries, and zero DOM/Node globals — making it ideal for protocol drivers, framing codecs, and test harnesses that accept an `ALLBlueChannel` without coupling to [`@allbluex/node`](https://www.npmjs.com/package/@allbluex/node) or [`@allbluex/web`](https://www.npmjs.com/package/@allbluex/web).

---

## Platform & Capability Support

| Capability | macOS | Windows | Linux | Web | MiniApp |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central / Web Bluetooth)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | ✅ | ✅ | — | — |
| **Bluetooth Classic** *(Apple MFi ExternalAccessory)* | ✅ | — | — | — | — |
| **USB** *(Bulk / Vendor / Printer / WebUSB)* | ✅ | ✅ | ✅ | ✅ | — |
| **Serial** *(UART / USB-Serial / Web Serial)* | ✅ | ✅ | ✅ | ✅ | — |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | — | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | — | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ | — | ✅ |

The matrix shows the transports available through compatible drivers using these shared contracts. Install the driver for the target platform.

---

## Installation

```sh
npm install @allbluex/core
# or
pnpm add @allbluex/core
```

---

## Package Role in the Ecosystem

```mermaid
flowchart TD
    LIB["Protocol / Codec Libraries (ESC/POS, TSPL, ZPL, Modbus, Telemetry)"]
    CORE["@allbluex/core (0 Dependencies · Dual ESM + CJS)"]
    NODE["@allbluex/node (NodeALLBlueChannel)"]
    WEB["@allbluex/web (WebALLBlueChannel)"]
    UMB["allbluex (Isomorphic Conditional Entry)"]

    LIB -- "types & errors only" --> CORE
    MINI["@allbluex/miniapp · BLE, TCP/UDP and hotspot"] --> CORE
    NET["@allbluex/net"] --> NODE
    NODE -- "implements" --> CORE
    WEB -- "implements" --> CORE
    UMB --> NODE
    UMB --> WEB
```

---

## Exported Channel & Namespace Contracts

### `ALLBlueNamespace` & `ALLBlueChannel`

Every byte-stream runtime exposes the 3-method `ALLBlueNamespace` (`open`, `devices`, `discover`) and the `ALLBlueChannel` (`AsyncDisposable` + WHATWG `ReadableStream` / `WritableStream`):

```ts
export type ConnectionState = "connecting" | "connected" | "disconnecting" | "disconnected";

export interface SignalOptions { signal?: AbortSignal }
export interface DeviceOptions extends SignalOptions {
  transport?: Transport;
  filter?: (device: ALLBlueDevice) => boolean;
}
export interface ReadOptions extends SignalOptions { timeoutMs?: number }
export interface WriteOptions extends SignalOptions { mode?: WriteMode }
export interface WatchOptions extends SignalOptions { queueCapacity?: number }

export interface ALLBlueChannel extends AsyncDisposable {
  readonly state: ConnectionState;
  readonly maxPacketSize: number;
  readonly writable: WritableStream<Uint8Array>;
  write(data: Uint8Array, options?: WriteOptions): Promise<void>;
  read(maxBytes?: number, options?: ReadOptions): Promise<Uint8Array>;
  readExact(length: number, options?: ReadOptions): Promise<Uint8Array>;
  tryRead(maxBytes?: number): Promise<Uint8Array>;
  clearReadBuffer(): Promise<void>;
  watch(options?: WatchOptions): ReadableStream<Uint8Array>;
  watchState(options?: SignalOptions): ReadableStream<ConnectionState>;
  setCustomFlow(config: CustomFlowConfig | null, options?: SignalOptions): Promise<void>;
  close(): Promise<void>;
  [Symbol.asyncDispose](): Promise<void>;
}

export interface ALLBlueNamespace {
  open(endpoint: Endpoint, options?: SignalOptions): Promise<ALLBlueChannel>;
  devices(options?: DeviceOptions): Promise<ALLBlueDevice[]>;
  discover(options?: DeviceOptions): ReadableStream<ALLBlueDevice>;
}
```

---

## Discriminated Unions: `Endpoint` & `ALLBlueDevice`

### `Endpoint` (`BleEndpoint | ClassicEndpoint | UsbEndpoint | SerialEndpoint | TcpEndpoint | UdpEndpoint`)

Hardware endpoints share `ringCapacity?: number` (inbound Track B ring buffer size in bytes; `0` or omitted uses the engine default `65536`) and discriminate on `transport`:

| Variant | `transport` | Required Fields | Optional Configuration Properties |
| :--- | :--- | :--- | :--- |
| `BleEndpoint` | `"ble"` | — | `deviceId`, `profile` (`BleProfile`), `serviceUuid`, `writeUuid`, `notifyUuid`, `flowUuid`, `writeWithResponse`, `writeMode` (`WriteMode`), `overrideChunkSize`, `connectTimeoutMs`, `customFlow`, `ringCapacity` |
| `ClassicEndpoint` | `"classic"` | `deviceId: string` | `sppUuid`, `mfiProtocol`, `secure` (`boolean`), `connectTimeoutMs`, `ringCapacity` |
| `UsbEndpoint` | `"usb"` | `vid: number`, `pid: number` | `serialNumber`, `interfaceNumber`, `inEndpoint`, `outEndpoint`, `backend` (`"auto" \| "usbprint" \| "winusb" \| "libusb"`), `androidFd`, `openTimeoutMs`, `ringCapacity` |
| `SerialEndpoint` | `"serial"` | — | `path`, `baudRate`, `dataBits` (`5 \| 6 \| 7 \| 8`), `parity` (`"none" \| "odd" \| "even"`), `stopBits` (`1 \| 2`), `flowControl` (`"none" \| "rts-cts" \| "xon-xoff"`), `androidFd`, `vid`, `pid`, `ringCapacity` |
| `TcpEndpoint` | `"net"` | `protocol: "tcp"`, `host`, `port` | Interface binding, connect timeout, keepalive and socket buffer sizes |
| `UdpEndpoint` | `"net"` | `protocol: "udp"`, `remoteHost`, `remotePort` | Local port, binding, broadcast, multicast group and datagram size limit |

### `ALLBlueDevice` & `DeviceDetail`

`devices()` and `discover()` yield `ALLBlueDevice` envelopes whose `detail` union narrows on `detail.kind` and whose `.toEndpoint()` helper produces a ready-to-open `Endpoint`:

```ts
export const transports = { all: 0, ble: 1, classic: 2, usb: 3, serial: 4, net: 5 } as const;
export type Transport = keyof typeof transports;

export type DeviceDetail =
  | { readonly kind: "ble"; readonly rssi: number; readonly connectable: boolean;
      readonly serviceUuids: readonly string[];
      readonly manufacturerData: ReadonlyArray<{ companyId: number; data: Uint8Array }> }
  | { readonly kind: "classic"; readonly paired: boolean; readonly rssi?: number;
      readonly sppUuids: readonly string[]; readonly mfiProtocols: readonly string[] }
  | { readonly kind: "usb"; readonly vid: number; readonly pid: number;
      readonly serialNumber?: string; readonly interfaceNumber?: number }
  | { readonly kind: "serial"; readonly path: string; readonly vid?: number;
      readonly pid?: number; readonly serialNumber?: string };

export interface ALLBlueDevice {
  readonly id: string;
  readonly name: string | null;
  readonly transport: Exclude<Transport, "all">;
  readonly detail: DeviceDetail;
  toEndpoint(): Endpoint;
}
```

---

## Flow Control Constants & `CustomFlowConfig`

`@allbluex/core` exports both string union types and frozen C-ABI numeric lookup tables:

| Constant Map | Type Alias | Values & C11 ABI Codes |
| :--- | :--- | :--- |
| `writeModes` | `WriteMode` | `default: 0`, `"single-packet": 1`, `chunked: 2`, `"ivt-ff03": 3`, `"custom-flow": 1000` |
| `bleProfiles` | `BleProfile` | `auto: 0`, `"ivt-ff00": 1`, `"fsc-uart": 2`, `custom: 1000` |
| `transports` | `Transport` | `all: 0`, `ble: 1`, `classic: 2`, `usb: 3`, `serial: 4`, `net: 5` |

```ts
export interface FlowDecision {
  creditDelta?: number;
  newMtu?: number;
}

export interface CustomFlowConfig {
  initialCredits: number;
  initialMtu?: number;
  parsePacket(packet: Uint8Array): FlowDecision;
}
```

---

## Typed `ALLBlueError` Hierarchy

Native C11 status codes and browser DOM exceptions map deterministically onto `ALLBlueError` subclasses via `errorFromStatus(status, message)`:

| Error Subclass | `status` | Typical Trigger |
| :--- | :---: | :--- |
| `InvalidArgumentError` | `-1` | Malformed UUID, negative length, or missing custom GATT UUIDs |
| `NotFoundError` | `-2` | Unmatched device/service/characteristic or cancelled browser chooser |
| `PermissionError` | `-3` | Missing OS device permissions, udev access, or browser `NotAllowedError` |
| `TimeoutError` | `-4` | `read` / `readExact` / connect deadline expired |
| `DisconnectedError` | `-5` | Peer link dropped or channel closed during active I/O |
| `PacketTooBigError` | `-6` | `"single-packet"` payload exceeds `channel.maxPacketSize` |
| `UnsupportedError` | `-7` | Unavailable transport on current host (e.g. Classic RFCOMM in browsers) |
| `BusyError` | `-8` | Interface/port exclusively claimed by another handle or state conflict |
| `IoError` | `-9` | Low-level bus transfer stall or OS I/O failure |
| `InternalError` | `-10` | Unexpected internal engine or WASM ABI fault |

---

## Writing Runtime-Agnostic Libraries Against `@allbluex/core`

```ts
import {
  DisconnectedError,
  TimeoutError,
  type ALLBlueChannel,
  type WriteMode,
} from "@allbluex/core";

export class FrameTransceiver {
  constructor(private readonly channel: ALLBlueChannel) {}

  async exchangeCommand(
    cmd: Uint8Array,
    expectedReplyLen: number,
    mode: WriteMode = "default",
  ): Promise<Uint8Array> {
    await this.channel.clearReadBuffer();
    await this.channel.write(cmd, { mode });
    try {
      return await this.channel.readExact(expectedReplyLen, { timeoutMs: 2_000 });
    } catch (err) {
      if (err instanceof TimeoutError || err instanceof DisconnectedError) {
        throw err;
      }
      throw err;
    }
  }
}
```

Callers in Node.js pass a `NodeALLBlueChannel` from `@allbluex/node`; browser callers pass a `WebALLBlueChannel` from `@allbluex/web` — zero changes to `FrameTransceiver`.

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
