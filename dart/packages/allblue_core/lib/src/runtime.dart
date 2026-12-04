import 'channel.dart';
import 'device.dart';
import 'endpoint.dart';
import 'open_retry.dart';
import 'transport.dart';

/// Predicate used to filter discovered [ALLBlueDevice] entries.
typedef DeviceFilter = bool Function(ALLBlueDevice device);

/// Pluggable backend runtime backing the global [ALLBlue] entrypoint.
abstract interface class ALLBlueRuntime {
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint);

  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  });

  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  });
}

/// Implemented by runtimes with an observable discovery lifecycle.
abstract interface class DiscoveryStateRuntime {
  Future<bool> isDiscovering(Transport transport);
  Stream<bool> watchDiscoveryState(Transport transport);
}

/// Runtimes that own both access preparation and bounded device opening.
abstract interface class OpenOptionsRuntime {
  Future<ALLBlueChannel> openWithOptions(ALLBlueEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  });
}
