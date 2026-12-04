# Process-default network selection

A lease affects new unbound sockets created by other code in the same process,
plus hostname lookups through the system resolver. Concurrent leases for the
same observed network share the override. A conflicting target returns busy.
After loss, callbacks and releases for the old generation cannot release a
replacement. An external change to the default is preserved when it can be
observed. Android exposes separate query and bind calls. It does not expose
an atomic compare-and-set with other libraries, or identify who last set an
identical network.

## Host primitives

| Host | Scope and evidence |
| --- | --- |
| Android | `ConnectivityManager.bindProcessToNetwork` and `getBoundNetworkForProcess` select and inspect the process default on API 23+. API 21–22 has the public static process-default methods, and the Java bridge accepts a framework `Network` on those versions. Portable numeric network handles require API 23+. [ConnectivityManager](https://developer.android.com/reference/android/net/ConnectivityManager#bindProcessToNetwork(android.net.Network)) · [Network handles and socket binding](https://developer.android.com/reference/android/net/Network#getNetworkHandle()) |
| iOS / macOS | Network.framework interface parameters apply to connections created with those parameters. Hotspot configuration manages Wi-Fi association. Neither supplies a reversible process default for arbitrary sockets and system DNS. [NWParameters](https://developer.apple.com/documentation/network/nwparameters/requiredinterface) · [NEHotspotConfigurationManager](https://developer.apple.com/documentation/networkextension/nehotspotconfigurationmanager) |
| Linux | `SO_BINDTODEVICE` applies to one socket. Joining a network namespace changes the calling thread's namespace, with capability requirements. Route configuration can affect other applications in the namespace. None meets the process lease contract. [socket(7)](https://man7.org/linux/man-pages/man7/socket.7.html) · [setns(2)](https://man7.org/linux/man-pages/man2/setns.2.html) |
| Windows | `IP_UNICAST_IF` selects an outgoing interface per socket. Network compartment selection changes the calling thread's compartment. Neither sets an application-wide default for arbitrary third-party sockets and DNS. [IP socket options](https://learn.microsoft.com/en-us/windows/win32/winsock/ipproto-ip-socket-options) · [SetCurrentThreadCompartmentId](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-setcurrentthreadcompartmentid) |
| Ordinary Web | Browser networking does not expose an OS process selector. Network Information exposes connection characteristics. [Network Information API](https://developer.mozilla.org/en-US/docs/Web/API/Network_Information_API) |
| WeChat, UniApp and Taro MiniApp | `TCPSocket.bindWifi` selects a particular Wi-Fi network for the TCP socket on Android. `UDPSocket.bind` selects a local port. Their host API contracts expose no process-default operation. [WeChat TCP](https://developers.weixin.qq.com/miniprogram/dev/api/network/tcp/TCPSocket.bindWifi.html) · [WeChat UDP](https://developers.weixin.qq.com/miniprogram/dev/api/network/udp/UDPSocket.bind.html) · [Taro TCP](https://docs.taro.zone/docs/apis/network/tcp/TCPSocket) · [UniApp network APIs](https://uniapp.dcloud.net.cn/api/request/request.html) |

## SDK applicability

| SDK / runtime | Android capability | Other host decision |
| --- | --- | --- |
| Rust sync / async | Shared native network engine, selected OS handle | iOS, macOS, Linux and Windows follow the OS limitations above. |
| C11 / C++17 | Same native lease, throwing and no-throw C++ forms | Same native platform decisions. |
| Dart VM / Flutter native | The Android host bridge can provide process scope | iOS, macOS, Windows and Linux follow their OS limits. Dart Web follows browser limits. |
| Go / cgo | Android application builds with the bridge can use the native lease | iOS, macOS, Windows and Linux follow their OS limits. |
| Python sync / async | Desktop wheels target Windows, macOS and Linux | All three lack the process selector. [Wheel platform table](../python/allblue/README.md) |
| TypeScript Node | The published resolver selects Windows, macOS and Linux desktop assets | All three report unsupported. [Resolver targets](../ts/packages/node/src/resolver.ts) |
| TypeScript Web | Browser host | Unsupported in the ordinary browser sandbox on any OS. |
| TypeScript MiniApp | Host sockets on Android do not grant the application controls of an Android Java process | WeChat, UniApp and Taro report unsupported, including on iOS. |
| JVM Java / Kotlin | Android AAR exposes the framework-network lease on API 21+ | Desktop JVM on Windows, macOS and Linux follows host limitations. |
| Zig | Android builds with registered JNI bridge can use the C ABI | iOS, macOS, Linux and Windows follow OS limits. |
| .NET | The published native runtimes are desktop targets | Windows, macOS and Linux follow OS limits. [Package assets](../dotnet/README.md) |
| Swift | SwiftPM publishes an Apple / Linux SDK | iOS, macOS and Linux follow OS limits. [Swift package](../Package.swift) |

Android owner tests exercise overlapping acquisition, conflicting targets,
restoration, external changes, loss and stale callbacks using an injected
connectivity service. Those fixtures do not establish the actual egress or
DNS used by a third-party socket on a connected Android device.

## Acquiring by Wi-Fi configuration

Rust callers can borrow an existing association or request one through the
same hotspot owner as TCP and UDP. The interactive flag allows joining;
a noninteractive acquisition can reuse a matching association. Hold the
returned lease while the third-party networking code runs.

```rust
let wifi = allblue_net::WifiHotspotConfig::new(
    allblue_net::SsidMatch::Exact("Station".into()),
);
let mut route = allblue_net::ProcessNetworkBinding::acquire_wifi(wifi, true)?;
let result = run_existing_discovery();
route.close()?;
result
```

C11 callers pass an `allblue_wifi_config_t` and the interactive flag to
`allblue_process_network_acquire_wifi`. In C++17 use
`ProcessNetworkBinding::acquire(wifi, true)` or its `acquire_nothrow` overload.
Closing restores the route before releasing this owner's hotspot reference.
If restoration fails, the handle remains valid for a retry. C finalizers can
use `allblue_process_network_free` for best-effort cleanup.

## Peer SDK calls

| SDK | Acquire from Wi-Fi | Acquire from a selected network | Release |
| --- | --- | --- | --- |
| Dart / Flutter | `await ProcessNetworkBinding.acquire(wifi: wifi, interactive: true)` | `await ProcessNetworkBinding.acquire(binding: selected)` | `await lease.close()` |
| Go | `net.AcquireProcessNetwork(ctx, net.ProcessNetworkTarget{Wifi: &wifi, Interactive: true})` | `net.AcquireProcessNetwork(ctx, net.ProcessNetworkTarget{Binding: &selected})` | `lease.Close()` |
| Python | `net.ProcessNetworkBinding.acquire(wifi=wifi, interactive=True)` | `net.ProcessNetworkBinding.acquire(binding=selected)` | `lease.close()` or a context manager |
| Java / Kotlin | `ProcessNetworkBinding.acquire(wifi, true)` | `ProcessNetworkBinding.acquire(selected)` | `lease.close()` or structured resource ownership |
| Zig | `try ProcessNetworkBinding.acquireWifi(wifi, true)` | `try ProcessNetworkBinding.acquire(selected)` | `try lease.close()` |
| .NET | `ProcessNetworkBinding.Acquire(wifi, interactive: true)` | `ProcessNetworkBinding.Acquire(selected)` | `lease.Close()` or `using` |
| Swift | `try await ProcessNetworkBinding.acquire(wifi: wifi, interactive: true)` | `try await ProcessNetworkBinding.acquire(binding: selected)` | `try lease.close()` |

Use the Java or Kotlin network package in a JVM application with the Android
host bridge installed. Android code can also acquire directly from a framework
`Network` using `io.allblue.android.ProcessNetworkBinding.acquire(network)`,
including API 21–22 where numeric network handles are unavailable. On the
published desktop, Web, and MiniApp targets the SDK reports unsupported.
