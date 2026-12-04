![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/miniapp

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![npm](https://img.shields.io/npm/v/@allbluex/miniapp?color=0a7ea4)](https://www.npmjs.com/package/@allbluex/miniapp)
[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)

Open Bluetooth LE, raw TCP and UDP channels from the mini-program host. Discover devices with application-supplied UDP probes or TCP candidates, and use the optional Wi-Fi helper to join a device hotspot. The runtime ships as TypeScript compiled to ESM and CommonJS and depends only on the shared ALLBlue contracts.

---

## Platform & Capability Support

| Capability | WeChat | UniApp | Taro |
| :--- | :---: | :---: | :---: |
| BLE (GATT Central) | ✅ | ✅ | ✅ |
| Raw TCP and UDP | ✅ | ✅ | ✅ |
| UDP probe and TCP candidate discovery | ✅ | ✅ | ✅ |
| Wi-Fi hotspot connection | ✅ | ✅ | ✅ |
| Nearby Wi-Fi scan on Android | ✅ | ✅ | ✅ |
| Nearby Wi-Fi scan on iOS | — | — | — |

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

Discovery and connection open the adapter on first use. Call `await ALLBlue.ble.adapterState()` for a passive snapshot or read `ALLBlue.ble.watchAdapterState()` for the initial value and changes. Cancel the reader when finished. An uninitialized host can report `unknown`; explicit Bluetooth permission denial yields `unauthorized`. A host without removable change listeners supplies a single snapshot. Discovery probes `wx`, `uni`, then `Taro`. Cancelling the reader stops the scan. Use the discovered endpoint to preserve the host-specific device ID, including on iOS.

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

`devices()` combines previously discovered and connected devices. Use `device.id` to open, `name` for display, and `detail.localName` for the name in the advertisement. The optional `detail.address` is an observed host address. Service data, TX power in dBm, and manufacturer records contain only host-supplied values. The legacy device field `macAddress` is populated when the advertisement includes a six-byte address after the company ID, or when the host device ID is itself a MAC.

## Raw TCP and UDP

Supply the device address and port from your configuration or a discovery result. TCP reads can span multiple arrivals. The connection deadline defaults to five seconds.

```ts
import { ALLBlue } from "@allbluex/miniapp";

const tcp = await ALLBlue.open({ transport: "net", protocol: "tcp", host, port, bindWifi: true }, {
  retry: { maxAttempts: 2, delayMs: 300, timeoutMs: 8000 },
});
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
import { ALLBlue } from "@allbluex/miniapp";

const wifi = { ssid, passphrase };
const tcp = await ALLBlue.open({
  transport: "net", protocol: "tcp", host, port: 9100, wifi,
}, { interactive: true });
try {
  await tcp.write(printBytes);
  // A host adapter with a confirmed per-socket UDP binding can share the association.
  const udp = await ALLBlue.open({
    transport: "net", protocol: "udp", remoteHost: host, remotePort: statusPort, wifi,
  }, { interactive: false });
  try {
    await tcp.close();
    await udp.write(statusQuery);
  } finally { await udp.close(); }
} finally { await tcp.close(); }
```

A silent open reuses a matching, observed association. An interactive open may invoke host Wi-Fi consent. Both paths verify the connected SSID with `getConnectedWifi`. Compatible pending opens share the join and each socket owns one reference. A confirmed change of SSID or BSSID, or a disconnected Wi-Fi observation, terminates dependent sockets with `networkLost`. The last release calls `stopWifi`; the OS controls whether the association persists.

TCP uses the host's confirmed BSSID binding on Android or an advertised `TCPSocket.connect` Wi-Fi binding option. The standard WeChat UDP `bind(port)` selects a local port. An injected UDP adapter can provide `bindWifi({BSSID})`, `onBindWifi`, and `offBindWifi` when its socket can confirm a per-network route. A UDP hotspot open reports `UnsupportedError` on hosts without this capability. Supplying `wifi` alongside an explicit binding reports `InvalidArgumentError`. [WeChat TCP connect](https://developers.weixin.qq.com/miniprogram/dev/api/network/tcp/TCPSocket.connect.html) · [WeChat UDP bind](https://developers.weixin.qq.com/miniprogram/dev/api/network/udp/UDPSocket.bind.html)

For a socket on the current network, omit `wifi`. Applications using the standalone `MiniAppWifiHotspot.connect()` helper can still pass its binding explicitly.

## Imported Taro hosts

Inject an imported host when it is unavailable globally. Use `configureMiniApp` for the shared namespace or create a separate namespace for each configuration.

```ts
import Taro from "@tarojs/taro";
import { createMiniAppALLBlue } from "allbluex/miniapp";

const ble = createMiniAppALLBlue({ api: Taro, preferredMtu: 247, allowUnnamedDevices: false });
const devices = await ble.devices();
```

`channel.disconnectReason` becomes available with the first disconnected state. Explicit close records `localClose`. The MiniApp Bluetooth connection-state event identifies `bluetoothLinkLost`. A socket error records `transportError` with its diagnostic. A bare host socket close gives `unknown` because the callback supplies no peer or network cause. A confirmed loss of the socket’s associated network records `networkLost`.

## Packet sizing and flow control

Android requests an ATT MTU between 23 and 512 and tracks subsequent MTU events. Each write fits the link payload (`ATT_MTU - 3`). Auto selection probes FF00, FFF0, then any writable characteristic. For IVT, FF03 notifications supply credits and a peer packet limit before FF01 data notifications start. Without FF03 the channel uses chunked writes.

Use `watch().getReader()` for BLE byte monitoring. Network channels also expose `watchPackets()` to retain incoming packet boundaries while `readExact()` consumes the ring buffer. `clearReadBuffer()` discards only buffered reads. BLE, TCP and UDP keep receiving while a watcher is the only consumer. The bounded pull buffer retains the latest bytes. Each watcher has its own queue: when full, it keeps its queued events and drops new events until its reader makes room. A paused watcher does not delay other subscribers. Older hosts have a built-in reader/writer fallback. Explicit `close()` works on hosts without async disposal.

---

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Interface information and UDP fallback

`await ALLBlue.net.interfaces()` uses the host's `getLocalIPAddress`. It returns
the current LAN address and, when reported, its IPv4 prefix. The WeChat API
reports neither a stable interface index nor a complete list of interfaces.
Hosts without this API return `UnsupportedError`. A UDP discovery request
with a selected interface also returns `UnsupportedError` because
`UDPSocket.bind(port)` selects only a local port.

```ts
const [link] = await ALLBlue.net.interfaces();
const reader = ALLBlue.discover({
  transport: "net",
  filter: device => isPrinterReply(device.detail.rawProbeResponse),
  net: {
    stopUdpOnFirstMatch: true,
    udpProbes: [
      { target: { kind: "directedBroadcast", cidr: localCidr }, port, payload },
      { target: { kind: "hostSweep", cidr: fallbackCidr, maxHosts: 14 },
        port, payload, startAfterMs: 700 },
    ],
  },
}).getReader();
try {
  console.log(link.localIp, (await reader.read()).value);
} finally {
  await reader.cancel();
}
```

Provide explicit IPv4 CIDRs. A sweep sends once to each selected host in ascending
order, up to 254 hosts, spaced 50 ms apart by default (minimum 25 ms), within
30 seconds of its scheduled start. A matching UDP reply closes this discovery's
UDP sockets and cancels its pending sends. TCP candidate checks run independently.

### Browse DNS-SD services on the host

Set `mdnsServiceTypes` to browse DNS-SD through a host that implements
`startLocalServiceDiscovery` and its result and stop callbacks. The same
`ALLBlue.discover` call can include UDP probes or TCP candidates. Stopping UDP
after a matching reply leaves the host DNS-SD scan running.

```ts
const reader = ALLBlue.discover({
  transport: "net",
  net: { mdnsServiceTypes: ["_pdl-datastream._tcp"] },
}).getReader();
try {
  const { value: printer } = await reader.read();
  if (printer) usePrinter(printer.toEndpoint());
} finally {
  await reader.cancel();
}
```

WeChat provides this API on supported Android clients, limits the host to one
service scan at a time, and ends each scan after 30 seconds. The adapter queues
scans on the same host object. The published WeChat API is unavailable on iOS
WeChat 7.0.18 and later. UniApp and Taro hosts can use this path when they expose
the same callbacks. Hosts that lack the API and custom mDNS destinations report
`UnsupportedError`. Results carry the resolved address, port, name, and type.
The host event omits TXT records and interface identity.

[WeChat DNS-SD](https://developers.weixin.qq.com/miniprogram/dev/api/network/mdns/wx.startLocalServiceDiscovery.html)

`await tcp.netInfo()` returns the last observed TCP addresses and ports.
Fields appear as the host reports `localInfo` or `remoteInfo` in socket message
events. The snapshot stays readable after close.

[WeChat local address](https://developers.weixin.qq.com/miniprogram/dev/api/device/network/wx.getLocalIPAddress.html) ·
[UDP port binding](https://developers.weixin.qq.com/miniprogram/dev/api/network/udp/UDPSocket.bind.html) ·
[TCP message metadata](https://developers.weixin.qq.com/miniprogram/dev/api/network/tcp/TCPSocket.onMessage.html)

Use the discovery watcher to drive a search indicator. It delivers the current
Boolean immediately. Namespaces using the same host object share the BLE scan.
A device snapshot does not start a search.

```ts
const sdk = createMiniAppALLBlue({ api });
const page = new AbortController();
const state = sdk.watchDiscoveryState("ble", { signal: page.signal });
const results = sdk.discover({ transport: "ble", signal: page.signal });
onPageClosed(() => page.abort());
await Promise.all([
  (async () => { for await (const active of state) showSearching(active); })(),
  (async () => { for await (const device of results) addDevice(device); })(),
]);
```

### BLE characteristic reads and packet limits

```ts
const channel = await ALLBlue.open({
  transport: "ble", deviceId, profile: "ivt-ff00", writeMode: "ivt-ff03",
  preferredMtu: 247, writeStallTimeoutMs: 3000,
});
try {
  const value = await channel.readCharacteristic("2a19", { serviceUuid: "180f", timeoutMs: 2000 });
  console.log(value, await channel.mtu());
  await channel.write(payload);
} finally {
  await channel.close();
}
```

A read matches the host device, service and characteristic. A service can be omitted for a unique characteristic. A subscribed characteristic cannot distinguish a read response from a notification. After a read times out, that target stays busy until its outstanding reply arrives or the connection closes.

On Android, the host MTU response or change event supplies the ATT MTU. The snapshot reports ATT MTU, its write payload limit, the IVT peer announcement, and the sender's effective chunk size separately. A host without observable MTU changes raises `UnsupportedError` on `watchMtu()`. Cancel the reader when finished.

A positive stall timeout bounds each wait for a new credit. With `ivtFallbackOnCreditTimeout: true`, credit starvation switches the remaining bytes of that write to chunked mode. A host submission failure ends the write. Host submission success does not measure peripheral delivery.

For ordered profile selection, pass `profileCandidates` with `BleUuidMatch.exact`, `prefix`, or `pattern` selectors for the service and its characteristics. Prefixes and globs match lowercase canonical UUIDs. The resolver checks each candidate's write and notification properties before accepting it. Ambiguous matches raise `InvalidArgumentError`. Explicit profile configuration takes precedence. Call `await channel.profileInfo()` for the selected UUIDs and mode. Set `interChunkDelayMs` to pace successive chunks within one write.

### Bluetooth access and device selection

Call the shared access API from the user's Find Devices action. The default namespace resolves WeChat, UniApp, or Taro. An injected host passed to `createMiniAppALLBlue({ api })` follows the same sequence.

```ts
import { ALLBlue, AccessRequest } from "@allbluex/miniapp";

async function findScanner() {
  const request = AccessRequest.discover("ble");
  const access = await ALLBlue.requestAccess(request);
  if (access.status !== "ready" && access.status !== "requiresOperation") return;
  const reader = ALLBlue.discover({
    transport: "ble", interactive: access.status === "requiresOperation",
  }).getReader();
  try {
    const found = await reader.read();
    if (!found.done) return found.value.toEndpoint();
  } finally {
    await reader.cancel();
  }
}
```

Open makes one attempt by default. An optional retry budget covers access preparation, stopping an SDK-owned scan, connecting to the selected device and waiting between attempts. BLE connect retries wait for the host to acknowledge cleanup. If a cancelled connect is still pending, another open of that device returns busy until its callback settles and any late connection is closed.

Show the discovered devices in the application and open the user's chosen endpoint. Use `ALLBlue.accessStatus(AccessRequest.open(endpoint))` for a silent check. Use `ALLBlue.open(endpoint, { interactive: true })` from the connect button on hosts that can grant consent only during the operation. Snapshots and passive reconnects never initialize Bluetooth to obtain permission. The three host adapters use the methods available on the configured host. Their BLE discovery and socket APIs expose no standalone hardware chooser, Classic pairing, RFCOMM or MFi accessory session.
