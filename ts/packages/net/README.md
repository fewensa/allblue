![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# @allbluex/net

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

Dolphin exposes native TCP/UDP channels and the `WifiHotspot` helper to Node.js through `@allbluex/node`. The package also exports the endpoint and discovery types from `@allbluex/core`.

## Platform & Capability Support

| Capability | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ |

Supply the remote host and port to open a channel. Discovery uses the UDP probes,
DNS-SD service types and TCP candidates supplied by the application. Discovered
devices retain their network binding when converted to endpoints. Hotspot
sessions expose the gateway reported by the host and release the association
when closed.

## Exchange bytes with a TCP peer

```sh
npm install @allbluex/net
```

```ts
import { ALLBlue } from "@allbluex/net";

async function exchange(host: string, port: number, request: Uint8Array, replyLength: number) {
  const channel = await ALLBlue.open({ transport: "net", protocol: "tcp", host, port });
  try {
    await channel.write(request);
    return await channel.readExact(replyLength, { timeoutMs: 2000 });
  } finally {
    await channel.close();
  }
}
```

TCP can split or combine writes. For a datagram protocol, open a UDP endpoint with `remoteHost` and `remotePort`, attach a reader to `channel.watchPackets()` before writing, and consume one `value.data` per reply. Cancel the reader when finished. Use `watch()` to observe the byte stream independently of buffered reads.

## Select the network interface

Pass `net.udpProbes`, `net.mdnsServiceTypes` or `net.tcpCandidates` to `ALLBlue.discover({ transport: "net", net })`. A UDP sighting includes the raw response so the application can identify its device. Use `device.toEndpoint()` to retain the selected interface.

On Node, `ALLBlue.net.interfaces()` lists one row per IPv4 address on an up
interface. Select the local address connected to the device network. Use
`directedBroadcast` with an explicit subnet and limit each `hostSweep` to the
intended number of addresses.

```ts
const bind = (await ALLBlue.net.interfaces()).find(row => row.localIp === selectedAddress);
if (!bind) throw new Error("The selected interface is unavailable");
const reader = ALLBlue.discover({
  transport: "net",
  filter: device => device.detail?.kind === "net"
    && isPrinterReply(device.detail.rawProbeResponse),
  net: {
    bind,
    stopUdpOnFirstMatch: true,
    udpProbes: [
      { target: { kind: "directedBroadcast", cidr: "192.168.4.0/24" }, port, payload },
      { target: { kind: "hostSweep", cidr: "192.168.5.0/28", maxHosts: 14 },
        port, payload, startAfterMs: 700 },
    ],
  },
}).getReader();
try {
  const { value: printer } = await reader.read();
  if (printer) usePrinter(printer.toEndpoint());
} finally {
  await reader.cancel();
}
```

The first UDP response accepted by the filter cancels pending UDP probes.
TCP and DNS-SD discovery can continue while the reader stays open. Ordinary
browsers report raw discovery and interface listing as unsupported. MiniApp
uses the network capabilities supplied by its host.

If the device provides its own access point, `WifiHotspot.connect` returns a session with `info.binding` and any gateway the OS reports. Use that binding on the endpoint and keep the session open while communicating. For WeChat, UniApp or Taro, use the [MiniApp transport](https://www.npmjs.com/package/@allbluex/miniapp).
