import '../device.dart';
import '../exception.dart';
import '../net.dart';

Never _unsupported() =>
    throw const ALLBlueUnsupportedException('Native networking is unavailable');

Stream<ALLBlueDevice> discoverNet(NetDiscoveryOptions options) =>
    Stream.error(const ALLBlueUnsupportedException(
        'Native network discovery is unavailable'));

abstract final class WifiHotspot {
  static Future<List<WifiAccessPoint>> scan(
          {Duration timeout = const Duration(seconds: 30)}) async =>
      _unsupported();
  static Future<WifiHotspotInfo?> currentNetwork() async => _unsupported();
  static Future<WifiHotspotSession> connect(WifiHotspotConfig config) async =>
      _unsupported();
}
