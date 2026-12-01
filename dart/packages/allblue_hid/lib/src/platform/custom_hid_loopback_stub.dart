import 'dart:typed_data';

import '../hid_device.dart';
import '../hid_info.dart';

/// Stub for [CustomHidLoopbackDevice] on non-FFI platforms (such as Web).
final class CustomHidLoopbackDevice implements ALLBlueHidDevice {
  CustomHidLoopbackDevice._();

  static Future<CustomHidLoopbackDevice> open(
      {bool echoOutputToInput = false}) {
    throw UnsupportedError(
      'CustomHidLoopbackDevice requires dart:ffi (native platforms).',
    );
  }

  void pushInputReport(int reportId, Uint8List payload) {
    throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');
  }

  void disconnect() {
    throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');
  }

  List<(int reportId, Uint8List payload)> get recordedOutputs =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  Map<int, Uint8List> get storedFeatures =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Future<int> writeOutputReport(int reportId, Uint8List payload) =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Future<(int reportId, Uint8List data)> readInputReport({
    int maxBytes = 64,
    Duration timeout = const Duration(seconds: 5),
  }) =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Future<void> sendFeatureReport(int reportId, Uint8List payload) =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Future<Uint8List> getFeatureReport(int reportId, {int maxLength = 64}) =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Stream<HidInputReport> watchInputReports({int queueCapacity = 256}) =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Future<void> clearReadBuffer() =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');

  @override
  Future<void> close() =>
      throw UnsupportedError('CustomHidLoopbackDevice requires dart:ffi.');
}
