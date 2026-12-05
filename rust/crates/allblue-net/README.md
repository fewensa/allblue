![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-net

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

Dolphin connects the runtime-free Rust channel engine to TCP streams and UDP datagrams over Ethernet or Wi-Fi. Each open driver returns an `allblue_core::Channel`.

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ |

## Configure a connection

```toml
[dependencies]
allblue-net = "0.2"
allblue-core = "0.2"
```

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

## UDP framing and discovery

`UdpEndpoint::new` starts with a 1472-byte datagram limit. Set the local port when the peer sends replies to a fixed port. Subscribe with `watch_packets` before sending a request to receive each reply as its own packet. A TCP watcher sees chunks of a stream, so use the device protocol to identify complete TCP messages.

For discovery, populate `NetDiscoveryConfig` with the probes your device understands. A UDP probe specifies the payload, destination, port, repeat interval and optional response port. For DNS-SD, supply service types advertised by the device. Supply known host/port pairs as TCP candidates to check reachability.

[Observe an explicit hotspot session](../../../docs/HOTSPOT_SESSION_STATE.md) to track the selected association before opening a channel.

A hotspot session reports its binding even when the OS cannot report a gateway. Pass the session binding to the TCP or UDP endpoint and close the channel before releasing the session.

### Connected TCP addresses

A TCP channel opened through the Rust SDK can report which addresses the OS
selected, including its ephemeral source port. Both sync and async channels
expose the same immediate snapshot.

```rust
let channel = allblue::ALLBlue::open(allblue::net::TcpEndpoint::new(host, port))?;
if let Some(info) = channel.net_info()? {
    println!("local {:?}, peer {:?}", info.local, info.remote);
}
channel.close()?;
```

Each address is optional when the OS cannot report it. The snapshot stays
available after close while the channel handle is live. A UDP channel has no
TCP snapshot. C11 callers use `allblue_channel_net_info(channel, &info)`.
C++17 callers use `channel.net_info()` or `channel.net_info_nothrow()`.
The C query returns `ALLBLUE_ERR_UNSUPPORTED` for a non-TCP handle.

### Explicit process network binding

On Android, acquire a selected network through
`let mut lease = allblue_net::ProcessNetworkBinding::acquire(&selected)?;`.
While it is held, Android directs new unbound sockets and OS hostname lookups
through that network. `lease.close()?` restores the previous default on final
release if the process is still bound to the selected network. Per-socket
opens are independent of this operation. Existing sockets keep their route.

The C ABI offers `allblue_process_network_acquire` and
`allblue_process_network_release`. C++ offers
`allblue::ProcessNetworkBinding::acquire(selected)` with RAII and
`acquire_nothrow` / `close_nothrow`. Android applications can also use a
framework `Network` object directly with the host bridge's
`io.allblue.android.ProcessNetworkBinding.acquire(network)` and
try-with-resources. The Android app needs `ACCESS_NETWORK_STATE` and
`CHANGE_NETWORK_STATE` in its manifest.

[Per-platform primitives and binding coverage](../../../docs/PROCESS_NETWORK_BINDING.md)

### Android multicast reception

Declare `<uses-permission android:name="android.permission.CHANGE_WIFI_MULTICAST_STATE" />`
in the application manifest when using multicast. The Android bridge acquires
one Wi-Fi multicast lock before joining a UDP group or starting multicast
discovery. Each active listener and scan owns a reference. A failed join
releases its reference, and closing one listener preserves the lock for other
users. Unicast TCP and UDP do not acquire a multicast lock. Applications
open and close regular UDP channels and have no lock calls to make.

### Interface selection and delayed UDP discovery

`allblue::net::interfaces()?` returns one row per IPv4 address on each up
interface, including loopback. Keep the chosen row's binding to select that
specific local address. Selecting only an index schedules probes on each
matching address. Linux uses sysfs, Darwin queries interface media, Windows
uses adapter type, and Android uses network capabilities and link properties.
An unobserved type is `Unknown`. Android returns a numeric network handle
when the OS exposes one unambiguous network for that interface.

For a printer protocol, configure its request bytes, port and reply predicate.
The CIDRs below are explicitly supplied by the application.

```rust
use allblue::{net::*, ALLBlue, DeviceDetail, DeviceFilter};
use std::time::Duration;

let selected = interfaces()?.into_iter()
    .find(|i| i.binding.local_ip == Some(local_ip)).ok_or("missing link")?;
let probe = |target, delay| UdpProbeSpec {
    target, port: discovery_port, payload: query.to_vec(),
    interval: Duration::from_millis(100), start_after: Duration::from_millis(delay),
    response_port: None,
};
let options = NetDiscoveryConfig {
    bind: Some(selected.binding),
    udp_probes: vec![
        probe(UdpProbeTarget::DirectedBroadcast("192.168.4.0/24".into()), 0),
        probe(UdpProbeTarget::DirectedBroadcast("192.168.5.0/24".into()), 300),
        probe(UdpProbeTarget::HostSweep { cidr: "192.168.4.0/28".into(), max_hosts: 14 }, 700),
    ],
    stop_udp_on_first_match: true,
    ..Default::default()
};
let accept = DeviceFilter::new(|d| matches!(&d.detail, DeviceDetail::Net(n)
    if is_printer_reply(&n.raw_probe_response)));
let mut devices = ALLBlue::discover(options, Some(accept))?;
let first = devices.next();
devices.close();
```

Directed broadcast requires an IPv4 prefix of at most 30. A host sweep sends
once per address, up to 254 hosts, at least 25 ms apart. Each sweep expires
30 seconds after its configured start. A /31 includes both addresses and a
/32 includes its one address. Other prefixes exclude network and broadcast
addresses. An accepted UDP probe releases UDP sockets and cancels all remaining
UDP sends. Independently configured TCP candidates and DNS-SD browsing continue.
Close the subscription when the application is finished observing them.

C11 callers pass an optional parallel schedule array to
`allblue_discover_net`, a synchronous `filter`, and optionally `on_finished`.
An event-loop binding can set `defer_udp_match` and call
`allblue_net_accept_udp` on its live discoverer after its public filter accepts
a UDP probe reply. DNS-SD observations carry a service type and do not qualify.
The terminal callback receives a status and borrowed diagnostic. Explicit stop
drains callbacks. See the C++17 example and asynchronous C ABI test in
[c/tests/net_fallback_fixture.hpp](../../../c/tests/net_fallback_fixture.hpp).

The Linux multi-interface test expects two veth pairs in an isolated network
namespace. Bring up `lo`, both ends of `abnet/abpeer` and `abother/abunused`,
assign `192.0.2.2/24` and `192.0.2.3/24` to `abnet` and `198.51.100.2/24`
to `abother`, each with `broadcast +`. Run the built `test_cpp17_net` with
`ALLBLUE_TEST_VETH=1` and packet capture capability in that namespace.
It checks the source, directed destination and payload on the selected peer
and checks that the competing peer receives no probe.
