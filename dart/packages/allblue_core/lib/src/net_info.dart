import 'channel.dart';

/// Addresses observed on an established TCP socket. Unavailable fields are null.
final class NetInfo {
  const NetInfo(
      {this.localIp,
      this.localPort,
      this.remoteIp,
      this.remotePort,
      this.localScopeId,
      this.remoteScopeId});
  final String? localIp;
  final int? localPort;
  final String? remoteIp;
  final int? remotePort;
  final int? localScopeId;
  final int? remoteScopeId;
}

abstract interface class NetInfoChannel implements ALLBlueChannel {
  NetInfo? get netInfo;
}

extension ConnectedSocketInfo on ALLBlueChannel {
  NetInfo? get netInfo {
    final channel = this;
    return channel is NetInfoChannel ? channel.netInfo : null;
  }
}
