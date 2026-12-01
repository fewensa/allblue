import '../channel.dart';
import '../device.dart';
import '../endpoint.dart';
import '../runtime.dart';
import '../transport.dart';

/// Fallback stub runtime for unsupported Dart targets.
ALLBlueRuntime createPlatformRuntime() => const _StubRuntime();

final class _StubRuntime implements ALLBlueRuntime {
  const _StubRuntime();

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) {
    throw UnsupportedError(
        'ALLBlue native runtime is unavailable on this platform');
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) {
    throw UnsupportedError(
        'ALLBlue native runtime is unavailable on this platform');
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    throw UnsupportedError(
        'ALLBlue native runtime is unavailable on this platform');
  }
}
