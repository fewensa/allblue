import '../device.dart';
import '../exception.dart';
import '../net.dart';
import '../options.dart';

Never _unsupported() =>
    throw const ALLBlueUnsupportedException('Native networking is unavailable');

Stream<ALLBlueDevice> discoverClassic(ClassicDiscoveryOptions options) =>
    Stream.error(const ALLBlueUnsupportedException(
        'Native Classic discovery is unavailable'));

Stream<ALLBlueDevice> discoverNet(NetDiscoveryOptions options) =>
    Stream.error(const ALLBlueUnsupportedException(
        'Native network discovery is unavailable'));

abstract final class WifiHotspot {
  static Future<List<WifiAccessPoint>> scan(
          {Duration timeout = const Duration(seconds: 30)}) async =>
      _unsupported();
  static Future<WifiHotspotInfo?> currentNetwork() async => _unsupported();
  static void cancelConnect() {}
  static Future<WifiHotspotSession> connect(WifiHotspotConfig config,
          {WifiConnectToken? cancelToken}) async {
    if (cancelToken?.isCancelled ?? false) {
      throw const ALLBlueCancelledException('Wi-Fi join cancelled');
    }
    return _unsupported();
  }
}
