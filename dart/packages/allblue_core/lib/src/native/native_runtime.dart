import '../channel.dart';
import '../custom_channel.dart';
import '../device.dart';
import '../endpoint.dart';
import '../open_retry.dart';
import '../runtime.dart';
import '../transport.dart';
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
final class NativeALLBlueRuntime implements ALLBlueRuntime, DiscoveryStateRuntime, OpenOptionsRuntime {
  const NativeALLBlueRuntime();

  @override
  Future<bool> isDiscovering(Transport transport) async => nativeIsDiscovering(transport);

  @override
  Stream<bool> watchDiscoveryState(Transport transport) => nativeDiscoveryState(transport);

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) => openWithOptions(endpoint);

  @override
  Future<ALLBlueChannel> openWithOptions(ALLBlueEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  }) {
    if (endpoint is CustomEndpoint) return openCustomDriver(endpoint, retry: retry, cancelToken: cancelToken);
    return withNativeOpenControl(retry, cancelToken, interactive, (request) => _open(endpoint, request));
  }

  Future<ALLBlueChannel> _open(ALLBlueEndpoint endpoint, NativeOpenRequest request) async {
    // Ensure ABI handshake succeeds on the caller isolate before spawning work.
    if (endpoint is! CustomEndpoint) AllblueNativeLibrary.instance;

    switch (endpoint) {
      case CustomEndpoint():
        return openCustomDriver(endpoint);
      case NetEndpoint():
        return FfiALLBlueChannel.fromAddress(await openNet(endpoint, request: request),
            tcp: endpoint is TcpEndpoint);
      case BleEndpoint():
        CustomFlowBridge? flowBridge;
        if (endpoint.customFlow != null) {
          flowBridge = CustomFlowBridge(endpoint.customFlow!);
        }
        try {
          final chAddress = await runOpenBle(
            endpoint,
            request: request,
            customFlowParseAddress: flowBridge?.nativeFunction.address,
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
        final chAddress = await runOpenClassic(endpoint, request: request);
        return FfiALLBlueChannel.fromAddress(chAddress);
      case UsbEndpoint():
        final chAddress = await runOpenUsb(endpoint, request: request);
        return FfiALLBlueChannel.fromAddress(chAddress);
      case SerialEndpoint():
        final chAddress = await runOpenSerial(endpoint, request: request);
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
  }) {
    AllblueNativeLibrary.instance;
    return openDiscoveryStream(
      transport: transport,
      filter: filter,
      queueCapacity: queueCapacity,
    );
  }
}
