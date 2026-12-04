import 'dart:typed_data';

import 'hid_exception.dart';
import 'hid_info.dart';
import 'hid_open_retry.dart';
import 'hid_runtime.dart';
import 'platform/hid_runtime_stub.dart'
    if (dart.library.ffi) 'ffi/ffi_hid_device.dart'
    if (dart.library.js_interop) 'web/web_hid_interop.dart' as platform_hid;

/// Unified 9-member standalone HID report device contract.
///
/// Report IDs (`0` = unnumbered, `1..255` = numbered) are always kept separate
/// from payload bytes identically across Desktop/Mobile FFI and WebHID.
abstract interface class ALLBlueHidDevice {
  static ALLBlueHidRuntime? _runtimeOverride;

  static ALLBlueHidRuntime get _runtime =>
      _runtimeOverride ?? platform_hid.createHidRuntime();

  /// Registers a custom [ALLBlueHidRuntime] (for tests or custom adapters).
  static void registerRuntime(ALLBlueHidRuntime? runtime) {
    _runtimeOverride = runtime;
  }

  /// 1. Returns an immediate snapshot of attached HID devices.
  static Future<List<ALLBlueHidInfo>> devices({HidDeviceFilter? filter}) {
    return _runtime.devices(filter: filter);
  }

  /// Reads the standalone HID discovery state without starting discovery.
  static Future<bool> isDiscovering() async {
    final runtime = _runtime;
    if (runtime is HidDiscoveryStateRuntime) {
      return (runtime as HidDiscoveryStateRuntime).isDiscovering();
    }
    throw const ALLBlueHidUnsupportedException(
        'Runtime has no HID discovery state');
  }

  /// Emits the current state and each subsequent activity transition.
  static Stream<bool> watchDiscoveryState() {
    final runtime = _runtime;
    if (runtime is HidDiscoveryStateRuntime) {
      return (runtime as HidDiscoveryStateRuntime).watchDiscoveryState();
    }
    return Stream.error(const ALLBlueHidUnsupportedException(
        'Runtime has no HID discovery state'));
  }

  /// 2. Streams live HID device arrivals until the subscription is canceled.
  static Stream<ALLBlueHidInfo> discover({
    HidDeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    return _runtime.discover(filter: filter, queueCapacity: queueCapacity);
  }

  /// 3. Opens a discovered HID device by its [ALLBlueHidInfo] descriptor.
  static Future<ALLBlueHidDevice> open(
    ALLBlueHidInfo info, {
    HidOpenRetry? retry,
    HidOpenCancelToken? cancelToken,
  }) {
    final runtime = _runtime;
    if (retry == null && cancelToken == null) return runtime.open(info);
    if (runtime is HidNativeOpenRuntime) {
      return (runtime as HidNativeOpenRuntime).openSelected(
          info.path.isNotEmpty ? info.path : info.id, retry, cancelToken);
    }
    return HidHostOpenScope.run(retry, cancelToken, () => runtime.open(info));
  }

  /// Convenience opener using an exact UTF-8 device ID or OS path.
  static Future<ALLBlueHidDevice> openPath(
    String deviceIdOrPath, {
    HidOpenRetry? retry,
    HidOpenCancelToken? cancelToken,
  }) {
    final runtime = _runtime;
    if (retry == null && cancelToken == null) {
      return runtime.openPath(deviceIdOrPath);
    }
    if (runtime is HidNativeOpenRuntime) {
      return (runtime as HidNativeOpenRuntime)
          .openSelected(deviceIdOrPath, retry, cancelToken);
    }
    return HidHostOpenScope.run(
        retry, cancelToken, () => runtime.openPath(deviceIdOrPath));
  }

  /// Opens an already granted Android USB descriptor. Keep it open until the
  /// future completes. The returned device owns its independent descriptor.
  static Future<ALLBlueHidDevice> openAndroidFd(
    int fd,
    int interfaceNumber, {
    HidOpenRetry? retry,
    HidOpenCancelToken? cancelToken,
  }) async {
    if (fd < 0 ||
        fd > 0x7fffffff ||
        interfaceNumber < 0 ||
        interfaceNumber > 255) {
      throw const ALLBlueHidInvalidArgException(
          'Invalid USB descriptor or interface');
    }
    final runtime = _runtime;
    if (runtime is HidNativeOpenRuntime) {
      return (runtime as HidNativeOpenRuntime)
          .openGrantedFd(fd, interfaceNumber, retry, cancelToken);
    }
    throw const ALLBlueHidUnsupportedException(
        'Android USB descriptor handoff unavailable');
  }

  /// 4. Writes an output report (`reportId == 0` unnumbered, `1..255` numbered).
  ///
  /// Returns the number of payload bytes written.
  Future<int> writeOutputReport(int reportId, Uint8List payload);

  /// 5. Reads one discrete input report from Track B, waiting up to [timeout].
  ///
  /// Returns `(reportId, payload)` where `reportId == 0` indicates an
  /// unnumbered report and `1..255` indicates a numbered report.
  Future<(int reportId, Uint8List data)> readInputReport({
    int maxBytes = 64,
    Duration timeout = const Duration(seconds: 5),
  });

  /// 6. Sends a feature report (`reportId == 0` unnumbered, `1..255` numbered).
  Future<void> sendFeatureReport(int reportId, Uint8List payload);

  /// 7. Retrieves a feature report payload without any leading report ID byte.
  Future<Uint8List> getFeatureReport(int reportId, {int maxLength = 64});

  /// 8. Opens an independent Track A Broadcast-Tee input report stream.
  ///
  /// Listening to [watchInputReports] never steals reports from [readInputReport].
  Stream<HidInputReport> watchInputReports({int queueCapacity = 256});

  /// Discards queued Track B input reports without affecting Track A watchers.
  Future<void> clearReadBuffer();

  /// 9. Closes the device idempotently and releases underlying resources.
  Future<void> close();
}
