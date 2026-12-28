import 'dart:ffi';

import '../access.dart';
import '../channel.dart';
import '../custom_channel.dart';
import '../device.dart';
import '../endpoint.dart';
import '../open_retry.dart';
import '../runtime.dart';
import '../transport.dart';
import 'access.dart';
import 'custom_flow_bridge.dart';
import 'discovery_state.dart';
import 'ffi_channel.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'open_control.dart';
import 'watcher_doorbell.dart';
import 'worker_isolate.dart';

/// Creates the native `dart:ffi` runtime backed by `liballblue`.
ALLBlueRuntime createPlatformRuntime() => const NativeALLBlueRuntime();

/// Native FFI implementation of [ALLBlueRuntime].
final class NativeALLBlueRuntime
    implements
        ALLBlueRuntime,
        TransportCapabilitiesRuntime,
        ALLBlueAccessRuntime,
        InteractiveDiscoveryRuntime,
        DiscoveryStateRuntime,
        OpenOptionsRuntime {
  const NativeALLBlueRuntime();

  @override
  Set<Transport> get supportedTransports {
    final library = AllblueNativeLibrary.instance.library;
    const symbol = 'allblue_supported_transports';
    if (!library.providesSymbol(symbol)) return const {};
    final mask =
        library.lookupFunction<Uint32 Function(), int Function()>(symbol)();
    return {
      for (final kind in Transport.values)
        if (kind != Transport.all && (mask & (1 << kind.code)) != 0) kind,
    };
  }

  @override
  Future<AccessResult> requestAccess(AccessRequest request) =>
      nativeAccess(request, interactive: true);

  @override
  Future<AccessResult> accessStatus(AccessRequest request) =>
      nativeAccess(request, interactive: false);

  @override
  Future<bool> isDiscovering(Transport transport) async =>
      nativeIsDiscovering(transport);

  @override
  Stream<bool> watchDiscoveryState(Transport transport) =>
      nativeDiscoveryState(transport);

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) =>
      openWithOptions(endpoint);

  @override
  Future<ALLBlueChannel> openWithOptions(
    ALLBlueEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  }) {
    if (endpoint is CustomEndpoint) {
      return openCustomDriver(endpoint, retry: retry, cancelToken: cancelToken);
    }
    return withNativeOpenControl(
      retry,
      cancelToken,
      interactive,
      (request) => _open(endpoint, request),
    );
  }

  Future<ALLBlueChannel> _open(
    ALLBlueEndpoint endpoint,
    NativeOpenRequest request,
  ) async {
    // Ensure ABI handshake succeeds on the caller isolate before spawning work.
    if (endpoint is! CustomEndpoint) AllblueNativeLibrary.instance;

    switch (endpoint) {
      case CustomEndpoint():
        return openCustomDriver(endpoint);
      case NetEndpoint():
        return FfiALLBlueChannel.fromAddress(
          await withNativeNet(endpoint, nativeOpen(request)),
          tcp: endpoint is TcpEndpoint,
        );
      case BleEndpoint():
        CustomFlowBridge? flowBridge;
        if (endpoint.customFlow != null) {
          flowBridge = CustomFlowBridge(endpoint.customFlow!);
        }
        try {
          final chAddress = await withNativeBle(
            endpoint,
            nativeOpen(request),
            customFlowParseAddress: flowBridge?.nativeFunction.address,
            customFlowToken: flowBridge?.token,
          );
          return FfiALLBlueChannel.fromAddress(
            chAddress,
            ble: true,
            initialCustomFlow: flowBridge,
          );
        } on Object {
          flowBridge?.close();
          rethrow;
        }
      case ClassicEndpoint():
        final chAddress = await withNativeClassic(
          endpoint,
          nativeOpen(request),
        );
        return FfiALLBlueChannel.fromAddress(chAddress);
      case UsbEndpoint():
        final chAddress = await withNativeUsb(endpoint, nativeOpen(request));
        return FfiALLBlueChannel.fromAddress(chAddress);
      case SerialEndpoint():
        final chAddress = await withNativeSerial(endpoint, nativeOpen(request));
        return FfiALLBlueChannel.fromAddress(chAddress);
    }
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) async {
    AllblueNativeLibrary.instance;
    final all = await runListDevices(transport);
    if (filter == null) {
      return List<ALLBlueDevice>.unmodifiable(all);
    }
    return List<ALLBlueDevice>.unmodifiable(all.where(filter));
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) =>
      discoverWithAccess(
        transport: transport,
        interactive: false,
        filter: filter,
        queueCapacity: queueCapacity,
      );

  @override
  Stream<ALLBlueDevice> discoverWithAccess({
    required Transport transport,
    required bool interactive,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    AllblueNativeLibrary.instance;
    return openDiscoveryStream(
      transport: transport,
      interactive: interactive,
      filter: filter,
      queueCapacity: queueCapacity,
    );
  }
}
