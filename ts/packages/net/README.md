# @allbluex/net

| Capability | Native hosts | Browser |
| --- | --- | --- |
| TCP streams and UDP datagrams | ✅ | — |
| UDP probes, DNS-SD and TCP reachability | ✅ | — |
| Per-socket interface binding | ✅ | — |
| Nearby Wi-Fi access points | ✅ except iOS | — |
| Wi-Fi hotspot association | ✅ with host permissions | — |

Supply the remote host and port to open a channel. Discovery uses the UDP probes,
DNS-SD service types and TCP candidates supplied by the application. Discovered
devices retain their network binding when converted to endpoints. Hotspot
sessions expose the gateway reported by the host and release the association
when closed.
