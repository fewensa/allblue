import 'dart:typed_data';

enum NetProtocol { tcp, udp }

final class NetworkBinding {
  const NetworkBinding(
      {this.interfaceName,
      this.interfaceIndex,
      this.localIp,
      this.networkHandle});
  final String? interfaceName;
  final int? interfaceIndex;
  final String? localIp;
  final int? networkHandle;
}

final class TcpKeepalive {
  const TcpKeepalive(
      {this.idle = const Duration(seconds: 10),
      this.interval = const Duration(seconds: 3),
      this.retries = 3});
  final Duration idle;
  final Duration interval;
  final int retries;
}

enum UdpProbeKind { subnetBroadcast, globalBroadcast, multicast, unicast }

final class UdpProbeTarget {
  const UdpProbeTarget.subnetBroadcast()
      : kind = UdpProbeKind.subnetBroadcast,
        host = null;
  const UdpProbeTarget.globalBroadcast()
      : kind = UdpProbeKind.globalBroadcast,
        host = null;
  const UdpProbeTarget.multicast(String this.host)
      : kind = UdpProbeKind.multicast;
  const UdpProbeTarget.unicast(String this.host) : kind = UdpProbeKind.unicast;
  final UdpProbeKind kind;
  final String? host;
}

final class UdpProbeSpec {
  const UdpProbeSpec(
      {required this.target,
      required this.port,
      required this.payload,
      this.interval = const Duration(seconds: 1),
      this.responsePort});
  final UdpProbeTarget target;
  final int port;
  final Uint8List payload;
  final Duration interval;
  final int? responsePort;
}

final class NetDiscoveryOptions {
  const NetDiscoveryOptions(
      {this.bind,
      this.udpProbes = const [],
      this.tcpCandidates = const [],
      this.mdnsServiceTypes = const [],
      this.mdnsDestination});
  final NetworkBinding? bind;
  final List<UdpProbeSpec> udpProbes;
  final List<(String host, int port)> tcpCandidates;
  final List<String> mdnsServiceTypes;
  final String? mdnsDestination;
}

enum WifiSecurity { open, wpa2Personal, wpa3Personal }

final class SsidMatch {
  const SsidMatch.exact(this.value) : isPrefix = false;
  const SsidMatch.prefix(this.value) : isPrefix = true;
  final String value;
  final bool isPrefix;
}

final class WifiAccessPoint {
  const WifiAccessPoint(this.ssid, this.security);
  final String ssid;
  final WifiSecurity security;
}

final class WifiHotspotConfig {
  const WifiHotspotConfig(
      {required this.ssid,
      this.passphrase,
      this.security = WifiSecurity.open,
      this.joinOnce = true,
      this.timeout = const Duration(seconds: 30)});
  final SsidMatch ssid;
  final String? passphrase;
  final WifiSecurity security;
  final bool joinOnce;
  final Duration timeout;
}

final class WifiHotspotInfo {
  const WifiHotspotInfo(
      {required this.ssid,
      required this.prefixLen,
      required this.binding,
      this.gatewayIp});
  final String ssid;
  final int prefixLen;
  final NetworkBinding binding;
  final String? gatewayIp;
  String? get localIp => binding.localIp;
}

abstract interface class WifiHotspotSession {
  WifiHotspotInfo get info;
  Future<void> close();
}
