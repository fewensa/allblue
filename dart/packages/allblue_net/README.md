![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_net

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

Dolphin is the native network transport for Dart and Flutter. Use `ALLBlueNet` to open a known endpoint or discover devices on a local network over Wi-Fi or Ethernet.

## Platform & Capability Support

| Capability | Android | iOS | macOS | Windows | Linux | Web |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ | ✅ | — |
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

## Keep UDP replies separate

Open a `UdpEndpoint(remoteHost: host, remotePort: port)` and subscribe to `channel.watchPackets()` before writing. Each `ALLBluePacket.data` contains one received datagram. The byte stream from `watch()` and buffered reads remain available independently.

`ALLBlueNet.discover(options)` returns a Dart stream. Use `NetDiscoveryOptions` to supply probe bytes, DNS-SD service types or known TCP candidates. Call `device.toEndpoint()` to carry the discovered interface into the connection. For a device SoftAP, keep the `WifiHotspotSession` returned by `WifiHotspot.connect` alive until the socket closes. Flutter Android apps also need the [Android host plugin](https://pub.dev/packages/allblue_flutter).
