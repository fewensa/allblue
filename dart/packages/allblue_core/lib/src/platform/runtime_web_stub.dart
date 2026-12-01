import '../channel.dart';
import '../device.dart';
import '../endpoint.dart';
import '../runtime.dart';
import '../transport.dart';

/// Placeholder Web runtime stub; transport packages wire WASM + Web APIs.
ALLBlueRuntime createPlatformRuntime() => const _WebStubRuntime();

final class _WebStubRuntime implements ALLBlueRuntime {
  const _WebStubRuntime();

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) {
    throw UnsupportedError(
      'Web transport runtime is not registered. Register a Web transport '
      'package runtime before calling ALLBlue.open on Flutter Web.',
    );
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) {
    throw UnsupportedError(
      'Web transport runtime is not registered. Register a Web transport '
      'package runtime before calling ALLBlue.devices on Flutter Web.',
    );
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    throw UnsupportedError(
      'Web transport runtime is not registered. Register a Web transport '
      'package runtime before calling ALLBlue.discover on Flutter Web.',
    );
  }
}
