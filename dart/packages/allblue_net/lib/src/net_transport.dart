import 'package:allblue_core/allblue_core.dart';

abstract final class ALLBlueNet {
  static Future<List<NetInterface>> interfaces() => nativeNetInterfaces();

  static Future<ALLBlueChannel> open(NetEndpoint endpoint) =>
      ALLBlue.open(endpoint);
  static Stream<ALLBlueDevice> discover(NetDiscoveryOptions options) =>
      ALLBlue.discover(transport: Transport.net, net: options);
}
