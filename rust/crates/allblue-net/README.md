![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-net

## Platform & Capability Matrix

| Capability | Linux | Windows | macOS | iOS | Android |
| --- | :---: | :---: | :---: | :---: | :---: |
| Raw TCP streams and UDP datagrams | ✅ | ✅ | ✅ | ✅ | ✅ |
| UDP probes, DNS-SD and TCP candidate discovery | ✅ | ✅ | ✅ | ✅ | ✅ |
| Per-socket interface binding | ✅ | ✅ | ✅ | ✅ | ✅ |
| Nearby Wi-Fi access point scan | ✅ | ✅ | ✅ | — | ✅ |
| Hotspot association and dynamic gateway | ✅ | ✅ | ✅ | ✅ | ✅ |

Use the same endpoints over wired Ethernet and Wi-Fi. Supply a host and port to
open a channel directly, or provide UDP probe payloads, DNS-SD service types or
TCP candidates in a `NetDiscoveryConfig`. UDP sightings carry the response bytes
and DNS-SD sightings carry the resolved hostname, port and TXT records.

```rust
use allblue_core::{ChannelConfig, Result, WriteMode};
use allblue_net::{TcpChannelDriver, TcpEndpoint};

fn send(host: &str, port: u16, bytes: &[u8]) -> Result<()> {
    let channel = TcpChannelDriver::open(TcpEndpoint::new(host, port), ChannelConfig::default())?;
    channel.write(bytes, WriteMode::Default)?;
    channel.close()
}
```

TCP channels support streaming reads and kernel write backpressure. Use
`watch_packets` on UDP channels to retain individual datagram boundaries.

For direct access to a device hotspot, keep the `WifiHotspotSession` alive
while using its gateway address and network binding. Linux association uses
NetworkManager's `nmcli`. Android requires a host context and runtime
permissions for the requested radio operations. Apple host applications can
adapt the network usage and entitlement examples under `platforms/apple`.
