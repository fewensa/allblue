import '../hid_device.dart';
import '../hid_info.dart';
import '../hid_runtime.dart';

/// Fallback HID runtime stub for unsupported platforms.
ALLBlueHidRuntime createHidRuntime() => const _StubHidRuntime();

final class _StubHidRuntime implements ALLBlueHidRuntime {
  const _StubHidRuntime();

  @override
  Future<List<ALLBlueHidInfo>> devices({HidDeviceFilter? filter}) {
    throw UnsupportedError('allblue_hid is not supported on this platform.');
  }

  @override
  Stream<ALLBlueHidInfo> discover({
    HidDeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    throw UnsupportedError('allblue_hid is not supported on this platform.');
  }

  @override
  Future<ALLBlueHidDevice> open(ALLBlueHidInfo info) {
    throw UnsupportedError('allblue_hid is not supported on this platform.');
  }

  @override
  Future<ALLBlueHidDevice> openPath(String deviceIdOrPath) {
    throw UnsupportedError('allblue_hid is not supported on this platform.');
  }
}
