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
      this.responsePort,
      this.localPort});
  final UdpProbeTarget target;
  final int port;
  final Uint8List payload;
  final Duration interval;
  final int? responsePort;
  final int? localPort;
}

final class NetDiscoveryOptions {
  const NetDiscoveryOptions(
      {this.bind,
      this.udpProbes = const [],
      this.tcpCandidates = const [],
      this.mdnsServiceTypes = const [],
      this.mdnsDestination,
      this.deduplicateResponses = true});
  final NetworkBinding? bind;
  final List<UdpProbeSpec> udpProbes;
  final List<(String host, int port)> tcpCandidates;
  final List<String> mdnsServiceTypes;
  final String? mdnsDestination;
  final bool deduplicateResponses;
}

enum WifiSecurity { open, wpa2Personal, wpa3Personal, unsupported }

final class SsidMatch {
  const SsidMatch.exact(this.value) : isPrefix = false;
  const SsidMatch.prefix(this.value) : isPrefix = true;
  final String value;
  final bool isPrefix;
}

enum WifiBand { band2Ghz, band5Ghz, band6Ghz, unknown }

abstract base class WifiRadioInfo {
  const WifiRadioInfo(
      {this.bssid, this.rssiDbm, this.frequencyMhz, this.seenTimestampMs});
  final String? bssid;
  final int? rssiDbm;
  final int? frequencyMhz;
  final int? seenTimestampMs;
  WifiBand get band => switch (frequencyMhz ?? 0) {
        >= 2400 && <= 2500 => WifiBand.band2Ghz,
        >= 4900 && <= 5900 => WifiBand.band5Ghz,
        >= 5925 && <= 7125 => WifiBand.band6Ghz,
        _ => WifiBand.unknown,
      };
}

final class WifiAccessPoint extends WifiRadioInfo {
  const WifiAccessPoint(this.ssid, this.security,
      {super.bssid, super.rssiDbm, super.frequencyMhz, super.seenTimestampMs});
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

final class WifiHotspotInfo extends WifiRadioInfo {
  const WifiHotspotInfo(
      {required this.ssid,
      required this.prefixLen,
      required this.binding,
      this.gatewayIp,
      super.bssid,
      super.rssiDbm,
      super.frequencyMhz,
      super.seenTimestampMs});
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

final class WifiConnectToken {
  bool _cancelled = false;
  final _listeners = <void Function()>{};
  bool get isCancelled => _cancelled;
  void addListener(void Function() listener) {
    if (_cancelled) {
      listener();
    } else {
      _listeners.add(listener);
    }
  }

  void removeListener(void Function() listener) => _listeners.remove(listener);
  void cancel() {
    _cancelled = true;
    for (final listener in _listeners.toList()) {
      listener();
    }
    _listeners.clear();
  }
}
