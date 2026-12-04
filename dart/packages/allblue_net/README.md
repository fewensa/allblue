![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_net

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

Dolphin is the native network transport for Dart and Flutter. Use `ALLBlueNet` to open a known endpoint or discover devices on a local network over Wi-Fi or Ethernet.

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Opt-in Dart TCP Socket channel** | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | — | ✅ | ✅ | ✅ | — |

Supply the remote host and port to open a channel. Discovery uses the UDP probes,
DNS-SD service types and TCP candidates supplied by the application. Discovered
devices retain their network binding when converted to endpoints. Hotspot
sessions expose the gateway reported by the host and release the association
when closed.

## Send a request over TCP

```sh
dart pub add allblue_net
```

For a device with a fixed-length reply, read exactly the number of bytes its protocol specifies:

```dart
import 'dart:typed_data';
import 'package:allblue_net/allblue_net.dart';

Future<Uint8List> exchange(
  String host, int port, Uint8List request, int replyLength,
) async {
  final channel = await ALLBlueNet.open(TcpEndpoint(host: host, port: port));
  try {
    await channel.write(request);
    return await channel.readExact(replyLength, timeout: const Duration(seconds: 2));
  } finally {
    await channel.close();
  }
}
```

## Use a live Dart `Socket` with an ALLBlue channel

On Dart VM and Flutter native targets, import `package:allblue_net/allblue_net_io.dart` to opt in to `DartTcpChannel`. It implements `ALLBlueChannel` and exposes **the same real `dart:io Socket` used for its one TCP connection**. `allblue_net.dart` remains the Web-safe entrypoint; `allblue_net_io.dart` imports `dart:io` and must not be imported by Web code. Use a conditional import in a cross-platform application.

```dart
import 'dart:io';
import 'dart:typed_data';
import 'package:allblue_net/allblue_net_io.dart';

Future<void> useExistingSocket(Socket connectedSocket) async {
  // Adopt before anyone subscribes to connectedSocket. On successful adoption
  // the channel owns its inbound subscription and closes the socket.
  final channel = DartTcpChannel.adopt(connectedSocket);
  try {
    final Socket origin = channel.socket; // identical(connectedSocket, origin)
    origin.setOption(SocketOption.tcpNoDelay, true);
    print('${origin.remoteAddress.address}:${origin.remotePort}');
    final reply = channel.readExact(4);
    await channel.write(Uint8List.fromList([1, 2, 3]));
    print(await reply);
  } finally {
    await channel.close();
  }
}
```

Alternatively, `await DartTcpChannel.connect(host, port, timeout: ..., tcpNoDelay: ..., sourceAddress: ..., sourcePort: ...)` opens and exposes one socket. It uses public `Socket.connect` and `Socket.setOption` APIs. Adoption of an already-listened socket throws `StateError` and leaves that caller-owned socket open. If the factory's connection or setup fails, no channel is returned and any newly opened socket is destroyed.

### Ownership and I/O contract

- The channel is the **sole inbound reader**. A sustained receiver can use only `watch`. While a watcher is attached and before the first pull read, the read track retains the newest `readBufferCapacity` bytes. A later pull read starts with that tail. `clearReadBuffer` clears only the read track. A caller must not call `socket.listen`, `socket.first`, or another stream consumer after adoption. An existing raw receiver must use channel reads or subscribe through `watch`. The public Dart Socket stream is single-subscription; exposing the object does not add a second reader.
- Socket metadata, `setOption(SocketOption.tcpNoDelay, ...)`, supported platform-specific `setRawOption`, and `getRawOption` can be used while the channel is live. Direct `socket.add` plus `await socket.flush()` can be mixed **sequentially** with awaited `channel.write` calls on the same connection. Coordinate overlapping raw and channel writes in the caller; no interleaving order is promised for them. `channel.write` queues channel writes in order and awaits the real `Socket.flush()` future. Flush completion means Dart's outgoing sink has drained to its underlying socket, **not** that the peer received or processed the bytes.
- `socket.close()` gracefully ends only the outgoing half of the connection. Inbound channel reads continue; later channel writes fail through the Dart sink. `socket.destroy()` aborts both directions and causes the channel to observe disconnect. Prefer `await channel.close()` to finish: it destroys the socket, cancels its subscription, fails pending reads and writes, and is idempotent. Do not independently close or destroy the raw socket while channel I/O is pending. A wrapper that publishes the socket as an `origin` remains responsible for clearing that reference when its device disconnects; observe `watchState()` or close the channel in that wrapper.
- On peer EOF, buffered final bytes remain readable, then `read` returns an empty list; an incomplete `readExact` fails with `ALLBlueDisconnectedException` and leaves its partial bytes for a later read. On stream error, buffered final bytes remain readable, then reads fail with the original socket error. Active `watch` streams receive that error, and `terminalError` holds it. `watchState` emits `disconnected` for EOF or error. Since the channel owns the raw read subscription, a second socket stream consumer cannot receive that error independently. Socket control or sink calls may themselves throw Dart socket errors.
- The read track has a 1 MiB default buffer and pauses the socket subscription at the chosen `readBufferCapacity` when no watcher is attached or a pull read has started. After the first pull read, draining the read track resumes the socket even in mixed read/watch use. Each `watch(queueCapacity: ...)` has its own queue when paused and reports overflow instead of silently dropping bytes. `WriteMode.defaultMode` and `singlePacket` are supported; TCP has no packet boundaries, and `singlePacket` is limited to 65536 bytes. `chunked`, `ivtFf03` and `customFlow` writes, and installing a custom flow parser, throw `ALLBlueUnsupportedException`.

The existing `ALLBlueNet.open(TcpEndpoint(...))` and `ALLBlue.open(...)` paths still use the native FFI transport by default. Its interface or Android network-handle binding, keepalive tuning, socket buffer sizes, and overflow policies are not accepted by the Dart factory. Use the native path when those are required. The native FFI socket cannot be converted into a public Dart `Socket` through supported Dart VM APIs; a second `Socket.connect` would create a different TCP connection.

## Keep UDP replies separate

Open a `UdpEndpoint(remoteHost: host, remotePort: port)` and subscribe to `channel.watchPackets()` before writing. Each `ALLBluePacket.data` contains one received datagram. The byte stream from `watch()` and buffered reads remain available independently.

`ALLBlueNet.discover(options)` returns a Dart stream. Use `NetDiscoveryOptions` to supply probe bytes, DNS-SD service types or known TCP candidates. Call `device.toEndpoint()` to carry the discovered interface into the connection. For a device SoftAP, keep the `WifiHotspotSession` returned by `WifiHotspot.connect` alive until the socket closes. Flutter Android apps also need the [Android host plugin](https://pub.dev/packages/allblue_flutter).

`final info = tcp.netInfo;` returns the connected socket's observed
`localIp`, `localPort`, `remoteIp` and `remotePort` on native TCP and
`DartTcpChannel`. This snapshot remains readable after close. Other channels
and native assets predating the query return null.

## Select an interface for UDP discovery

`ALLBlueNet.interfaces()` returns one row per IPv4 address on an up interface.
Use the row's binding to target the intended link. Supply the subnet explicitly
for a directed broadcast or bounded host sweep.

```dart
import 'package:allblue_core/allblue_core.dart' show ALLBlue, Transport;
import 'package:allblue_net/allblue_net.dart';

final link = (await ALLBlueNet.interfaces())
    .firstWhere((row) => row.bind.localIp == selectedAddress);
final subscription = ALLBlue.discover(
  transport: Transport.net,
  filter: (device) {
    final detail = device.detail;
    return detail is NetDetail && isPrinterReply(detail.rawProbeResponse);
  },
  net: NetDiscoveryOptions(
    bind: link.bind,
    stopUdpOnFirstMatch: true,
    udpProbes: [
      UdpProbeSpec(
        target: const UdpProbeTarget.directedBroadcast('192.168.4.0/24'),
        port: port,
        payload: query,
      ),
      UdpProbeSpec(
        target: const UdpProbeTarget.hostSweep('192.168.5.0/28', maxHosts: 14),
        port: port,
        payload: query,
        startAfter: const Duration(milliseconds: 700),
      ),
    ],
  ),
).listen(showDevice, onError: showDiscoveryError);
// On leaving the discovery screen:
await subscription.cancel();
```

The first UDP reply accepted by the filter cancels pending UDP probes. TCP and
DNS-SD discovery can continue while the subscription stays open. Dart Web
reports interface listing and raw socket discovery as unsupported.
