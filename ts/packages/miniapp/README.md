![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/miniapp

[![npm](https://img.shields.io/npm/v/@allbluex/miniapp?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/miniapp)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)

Open Bluetooth LE, raw TCP and UDP channels from the mini-program host. Discover devices with application-supplied UDP probes or TCP candidates, and use the optional Wi-Fi helper to join a device hotspot. The runtime ships as TypeScript compiled to ESM and CommonJS and depends only on the shared ALLBlue contracts.

---

## Platform & Capability Support

| Capability | WeChat Mini-Program | UniApp | Taro |
| :--- | :---: | :---: | :---: |
| BLE central discovery, GATT reads, writes and notifications | ✅ | ✅ | ✅ |
| Android MTU negotiation (host support required) | ✅ | ✅ | ✅ |
| IVT FF00, FSC UART and custom profiles | ✅ | ✅ | ✅ |
| Broadcast-Tee reads, watchers and credit flow | ✅ | ✅ | ✅ |
| Raw TCP, including per-socket `bindWifi` where supported | ✅ | ✅ | ✅ |
| Raw UDP with packet-preserving reads | ✅ | ✅ | ✅ |
| UDP probe discovery and TCP candidate checks | ✅ | ✅ | ✅ |
| Wi-Fi hotspot scan on Android | ✅ | ✅ | ✅ |
| Wi-Fi hotspot scan on iOS | — | — | — |
| Current Wi-Fi network and hotspot connection | ✅ | ✅ | ✅ |
| Classic Bluetooth, USB, serial and HID | — | — | — |

Capabilities depend on the underlying mini-program host, device and permissions. UniApp and Taro must expose the corresponding host APIs. On iOS the initial ATT payload limit is 20 bytes.

---

## Installation

```sh
npm install @allbluex/miniapp
# or
pnpm add @allbluex/miniapp
```

With the umbrella package installed, import the same API from `allbluex/miniapp`. Both entries keep Node and browser runtimes out of the mini-program bundle.

## Bluetooth LE discovery and communication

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

## Raw TCP and UDP

Supply the device address and port from your configuration or a discovery result. TCP reads can span multiple arrivals. The connection deadline defaults to five seconds.

```ts
import { ALLBlue } from "@allbluex/miniapp";

const tcp = await ALLBlue.open({ transport: "net", protocol: "tcp", host, port, bindWifi: true });
try {
  await tcp.write(request);
  const reply = await tcp.readExact(replyLength, { timeoutMs });
  handleReply(reply);
} finally {
  await tcp.close();
}
```

For UDP, each write sends one datagram and each packet watcher receives one event per incoming datagram. Byte watchers and buffered reads receive independent copies. The default send limit is 1472 bytes. Set `maxDatagramSize` up to 65507 if the host and network support it. An oversized write raises `PacketTooBigError`.

```ts
const udp = await ALLBlue.open({
  transport: "net", protocol: "udp", remoteHost, remotePort, localPort, broadcast,
});
const packets = udp.watchPackets().getReader();
try {
  await udp.write(datagram);
  const next = await packets.read();
  if (!next.done) handleReply(next.value.data);
} finally {
  await packets.cancel();
  await udp.close();
}
```

## Find devices on the local network

Provide a target address (unicast, broadcast or multicast), destination port and payload for each UDP probe. Set `responsePort` when the device replies to a fixed port. Otherwise the host chooses an ephemeral port. A probe sends once unless you set `intervalMs`. Optional TCP candidates check reachability against the host and port you supply.

```ts
const reader = ALLBlue.discover({
  transport: "net", signal,
  net: {
    udpProbes: [{ target: broadcastAddress, port: probePort, payload: probeBytes }],
    tcpCandidates: [{ host: candidateHost, port: candidatePort }],
  },
}).getReader();
try {
  const next = await reader.read();
  if (!next.done) {
    const device = next.value;
    if (device.detail.protocol === "udp") parseReply(device.detail.rawProbeResponse);
    const endpoint = device.toEndpoint();
    selectDevice(endpoint);
  }
} finally {
  await reader.cancel();
}
```

Discovery reports each address and port once. Cancellation and abort release sockets and timers. A TCP-only scan ends after its candidates finish.

## Join a device hotspot

`MiniAppWifiHotspot.scan()` returns nearby access points on Android and raises `UnsupportedError` on iOS. `currentNetwork()` returns the current association, or `null` when the host reports it is disconnected. A gateway or local address is present only when supplied by the host.

```ts
import { ALLBlue, MiniAppWifiHotspot } from "@allbluex/miniapp";

const hotspot = new MiniAppWifiHotspot();
const session = await hotspot.connect({ ssid, passphrase, partialInfo: false });
try {
  const channel = await ALLBlue.open({
    transport: "net", protocol: "tcp", host: session.info.gatewayIp ?? configuredHost,
    port, bind: session.info.binding,
  });
  try { await channel.write(request); }
  finally { await channel.close(); }
} finally {
  await session.close();
}
```

The TCP driver forwards `bindWifi` to the socket's connect options. On Android hosts with a separate binding API it first binds the socket to the connected BSSID and waits for confirmation. Routing support depends on the host. Closing the last helper session calls `stopWifi` to release the host Wi-Fi service. The OS controls whether the device stays associated.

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
