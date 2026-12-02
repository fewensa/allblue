![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/miniapp

[![npm](https://img.shields.io/npm/v/@allbluex/miniapp?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/miniapp)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)

Bring ALLBlue byte streams to mini-programs using the host's Bluetooth LE adapter. The runtime ships as TypeScript compiled to ESM and CommonJS and depends only on the shared ALLBlue contracts.

---

## Platform & Capability Support

| Capability | WeChat Mini-Program | UniApp | Taro |
| :--- | :---: | :---: | :---: |
| BLE central discovery, GATT reads, writes and notifications | ✅ | ✅ | ✅ |
| Android MTU negotiation (host support required) | ✅ | ✅ | ✅ |
| IVT FF00, FSC UART and custom profiles | ✅ | ✅ | ✅ |
| Broadcast-Tee reads, watchers and credit flow | ✅ | ✅ | ✅ |
| Classic Bluetooth, USB, serial and HID | — | — | — |

Bluetooth availability depends on the device, container and permissions granted by the user. On iOS the initial ATT payload limit is 20 bytes.

---

## Installation

```sh
npm install @allbluex/miniapp
# or
pnpm add @allbluex/miniapp
```

With the umbrella package installed, import the same API from `allbluex/miniapp`. Both entries keep Node and browser runtimes out of the mini-program bundle.

## Discovery and communication

The adapter opens on first use. Discovery probes `wx`, `uni`, then `Taro`. Cancelling the reader stops the scan. Use the discovered endpoint to preserve the host-specific device ID, including on iOS.

```ts
import { ALLBlue } from "@allbluex/miniapp";

const reader = ALLBlue.discover({ filter: device => device.name === "Printer" }).getReader();
try {
  const match = await reader.read();
  if (!match.done) {
    const channel = await ALLBlue.open(match.value.toEndpoint());
    try {
      await channel.write(Uint8Array.of(0x10, 0x04, 0x01));
      const status = await channel.readExact(1, { timeoutMs: 2000 });
      console.log(status[0]);
    } finally {
      await channel.close();
    }
  }
} finally {
  await reader.cancel();
}
```

`devices()` combines previously discovered and connected devices. Mini-program device records also carry `macAddress` when the advertisement includes a six-byte address after the company ID, or when the host device ID is itself a MAC.

## Imported Taro hosts

Inject an imported host when it is unavailable globally. Use `configureMiniApp` for the shared namespace or create a separate namespace for each configuration.

```ts
import Taro from "@tarojs/taro";
import { createMiniAppALLBlue } from "allbluex/miniapp";

const ble = createMiniAppALLBlue({ api: Taro, preferredMtu: 247, allowUnnamedDevices: false });
const devices = await ble.devices();
```

## Packet sizing and flow control

Android requests an ATT MTU between 23 and 512 and tracks subsequent MTU events. Each write fits the link payload (`ATT_MTU - 3`). Auto selection probes FF00, FFF0, then any writable characteristic. For IVT, FF03 notifications supply credits and a peer packet limit before FF01 data notifications start. Without FF03 the channel uses chunked writes.

Use `watch().getReader()` for independent packet monitoring while `readExact()` consumes the ring buffer. `clearReadBuffer()` discards only buffered reads. Older hosts have a built-in reader/writer fallback. Explicit `close()` works on hosts without async disposal.

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
