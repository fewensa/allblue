import 'dart:ffi';

import 'package:ffi/ffi.dart';

final class NativeBinding extends Struct {
  external Pointer<Utf8> interfaceName;
  @Uint32()
  external int interfaceIndex;
  external Pointer<Utf8> localIp;
  @Uint64()
  external int networkHandle;
}

final class NativeTcp extends Struct {
  @Uint32()
  external int structSize;
  external Pointer<Utf8> host;
  @Uint16()
  external int port;
  @Uint8()
  external int enableNagle;
  @Uint8()
  external int disableKeepalive;
  @Uint32()
  external int timeoutMs;
  @Uint32()
  external int idleSecs;
  @Uint32()
  external int intervalSecs;
  @Uint32()
  external int retries;
  @Size()
  external int recvBufferSize;
  @Size()
  external int sendBufferSize;
  external Pointer<NativeBinding> bind;
  @Size()
  external int readBufferCapacity;
  @Size()
  external int overflowPolicy;
  external Pointer<NativeWifiConfig> wifi;
}

final class NativeUdp extends Struct {
  @Uint32()
  external int structSize;
  external Pointer<Utf8> remoteHost;
  @Uint16()
  external int remotePort;
  @Uint16()
  external int localPort;
  @Uint16()
  external int maxDatagramSize;
  @Uint8()
  external int broadcast;
  external Pointer<Utf8> multicastGroup;
  external Pointer<NativeBinding> bind;
  external Pointer<NativeWifiConfig> wifi;
}

final class NativeProbe extends Struct {
  @Int32()
  external int target;
  external Pointer<Utf8> host;
  @Uint16()
  external int port;
  @Uint16()
  external int responsePort;
  @Uint32()
  external int intervalMs;
  external Pointer<Uint8> payload;
  @Size()
  external int payloadLen;
}

final class NativeProbeSchedule extends Struct {
  @Uint32()
  external int startAfterMs;
  @Uint16()
  external int maxHosts;
}

final class NativeNetInterface extends Struct {
  external NativeBinding bind;
  @Uint8()
  external int prefixLen;
  @Int32()
  external int kind;
}

typedef NativeNetFinished = Void Function(Int32, Pointer<Utf8>, Pointer<Void>);

final class NativeCandidate extends Struct {
  external Pointer<Utf8> host;
  @Uint16()
  external int port;
}

final class NativeNetOptions extends Struct {
  @Uint32()
  external int structSize;
  external Pointer<NativeBinding> bind;
  external Pointer<NativeProbe> probes;
  @Size()
  external int probeCount;
  external Pointer<Pointer<Utf8>> services;
  @Size()
  external int serviceCount;
  external Pointer<NativeCandidate> candidates;
  @Size()
  external int candidateCount;
  external Pointer<Utf8> mdnsDestination;
  @Uint8()
  external int repeatResponses;
  external Pointer<NativeProbeSchedule> schedules;
  external Pointer<Void> filter;
  external Pointer<NativeFunction<NativeNetFinished>> onFinished;
  @Uint8()
  external int stopUdpOnFirstMatch;
  @Uint8()
  external int deferUdpMatch;
}

final class NativeWifiPoint extends Struct {
  external Pointer<Utf8> ssid;
  @Int32()
  external int security;
}

final class NativeWifiInfo extends Struct {
  external Pointer<Utf8> ssid;
  @Uint8()
  external int prefixLen;
  external Pointer<Utf8> gatewayIp;
  external NativeBinding bind;
}

final class NativeWifiRadio extends Struct {
  external Pointer<Utf8> bssid;
  @Int16()
  external int rssiDbm;
  @Uint8()
  external int hasRssi;
  @Uint8()
  external int band;
  @Uint32()
  external int frequencyMhz;
  @Uint64()
  external int seenTimestampMs;
  @Uint8()
  external int hasTimestamp;
}

final class NativeWifiConfig extends Struct {
  @Uint32()
  external int structSize;
  external Pointer<Utf8> ssid;
  @Uint8()
  external int matchPrefix;
  @Uint8()
  external int persistent;
  @Int32()
  external int security;
  external Pointer<Utf8> passphrase;
  @Uint32()
  external int timeoutMs;
  external Pointer<Void> cancellation;
}
