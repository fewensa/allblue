import 'package:allblue_core/allblue_core.dart';

abstract final class ALLBlueNet {
  static Future<List<NetInterface>> interfaces() => nativeNetInterfaces();

  static Future<ALLBlueChannel> open(
    NetEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  }) =>
      ALLBlue.open(endpoint,
          interactive: interactive, retry: retry, cancelToken: cancelToken);

  static Stream<ALLBlueDevice> discover(
    NetDiscoveryOptions options, {
    DeviceFilter? filter,
    bool interactive = false,
  }) =>
      ALLBlue.discover(
          transport: Transport.net,
          net: options,
          filter: filter,
          interactive: interactive);
}
