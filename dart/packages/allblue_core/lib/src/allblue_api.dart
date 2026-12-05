import 'access.dart';
import 'channel.dart';
import 'custom_channel.dart';
import 'device.dart';
import 'endpoint.dart';
import 'exception.dart';
import 'net.dart';
import 'open_retry.dart';
import 'options.dart';
import 'platform/net_stub.dart' if (dart.library.ffi) 'native/net_api.dart'
    as network;
import 'platform/runtime_stub.dart'
    if (dart.library.ffi) 'native/native_runtime.dart'
    if (dart.library.js_interop) 'platform/runtime_web_stub.dart'
    as platform_runtime;
import 'runtime.dart';
import 'transport.dart';

/// Global 3-method ALLBlue entrypoint (`open`, `devices`, `discover`).
abstract final class ALLBlue {
  static ALLBlueRuntime? _runtimeOverride;

  static ALLBlueRuntime get _runtime =>
      _runtimeOverride ?? platform_runtime.createPlatformRuntime();

  /// Concrete transports exposed by the active runtime.
  static Set<Transport> get supportedTransports {
    final runtime = _runtime;
    return runtime is TransportCapabilitiesRuntime
        ? Set.unmodifiable((runtime as TransportCapabilitiesRuntime)
            .supportedTransports.where((kind) => kind != Transport.all))
        : const {};
  }

  static bool supportsTransport(Transport transport) {
    final available = supportedTransports;
    return transport == Transport.all ? available.isNotEmpty : available.contains(transport);
  }

  /// Registers a custom [ALLBlueRuntime] (used by Web or test backends).
  static void registerRuntime(ALLBlueRuntime? runtime) {
    _runtimeOverride = runtime;
  }

  /// Requests host access for a user-initiated operation.
  static Future<AccessResult> requestAccess(AccessRequest request) =>
      runtimeAccess(_runtime, request, interactive: true);

  /// Reads host prerequisites without prompting.
  static Future<AccessResult> accessStatus(AccessRequest request) =>
      runtimeAccess(_runtime, request, interactive: false);

  /// Opens a bidirectional [ALLBlueChannel] to [endpoint].
  static Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  }) {
    if (endpoint is CustomEndpoint) return openCustomDriver(endpoint, retry: retry, cancelToken: cancelToken);
    final runtime = _runtime;
    if (runtime is OpenOptionsRuntime) {
      return (runtime as OpenOptionsRuntime).openWithOptions(endpoint,
          interactive: interactive, retry: retry, cancelToken: cancelToken);
    }
    Future<ALLBlueChannel> open() async {
      if (runtime is! ALLBlueAccessRuntime) return runtime.open(endpoint);
      final prepared = await prepareOpenAccess(runtime, endpoint, interactive: interactive);
      HostOpenScope.current?.check();
      return runtime.open(prepared);
    }
    if (retry == null && cancelToken == null) return open();
    return HostOpenScope.run(retry, cancelToken, open);
  }

  /// Returns an immediate snapshot of discovered devices across [transport].
  static Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) {
    return _runtime.devices(transport: transport, filter: filter);
  }

  /// Reads activity without starting discovery or requesting access.
  static Future<bool> isDiscovering(Transport transport) async {
    final runtime = _runtime;
    if (runtime is DiscoveryStateRuntime) {
      return (runtime as DiscoveryStateRuntime).isDiscovering(transport);
    }
    throw const ALLBlueUnsupportedException('Runtime has no discovery state');
  }

  /// Emits the current state followed by each activity change.
  static Stream<bool> watchDiscoveryState({Transport transport = Transport.all}) {
    final runtime = _runtime;
    if (runtime is DiscoveryStateRuntime) {
      return (runtime as DiscoveryStateRuntime).watchDiscoveryState(transport);
    }
    return Stream.error(const ALLBlueUnsupportedException('Runtime has no discovery state'));
  }

  /// Streams live discovered devices across [transport].
  ///
  /// Canceling the returned subscription immediately stops underlying native
  /// radio scans and hotplug monitors.
  static Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
    NetDiscoveryOptions? net,
    ClassicDiscoveryOptions? classic,
    bool interactive = false,
  }) {
    if (classic != null) {
      final devices = network.discoverClassic(classic);
      return filter == null ? devices : devices.where(filter);
    }
    if (net != null) {
      return network.discoverNet(net, filter: filter, interactive: interactive);
    }
    final runtime = _runtime;
    if (runtime is InteractiveDiscoveryRuntime) {
      return (runtime as InteractiveDiscoveryRuntime).discoverWithAccess(
        transport: transport, interactive: interactive, filter: filter, queueCapacity: queueCapacity);
    }
    return runtime.discover(
      transport: transport,
      filter: filter,
      queueCapacity: queueCapacity,
    );
  }
}
