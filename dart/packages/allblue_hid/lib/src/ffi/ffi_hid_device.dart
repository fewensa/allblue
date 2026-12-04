import 'dart:async';
import 'dart:ffi';
import 'dart:typed_data';

import '../hid_device.dart';
import '../hid_exception.dart';
import '../hid_info.dart';
import '../hid_open_retry.dart';
import '../hid_runtime.dart';
import '../hid_write_report.dart';
import 'hid_bindings.dart';
import 'hid_discovery_state.dart';
import 'hid_doorbell.dart';
import 'hid_library_loader.dart';
import 'hid_open_control.dart';
import 'hid_output.dart';
import 'hid_worker.dart';

/// Creates the native `dart:ffi` HID runtime backed by `liballblue_hid`.
ALLBlueHidRuntime createHidRuntime() => const NativeHidRuntime();

/// Optional lifecycle hooks used by [CustomHidLoopbackDevice] so custom driver
/// vtable callbacks run on their owning driver Isolate.
final class CustomHidHooks {
  const CustomHidHooks({
    required this.writeOutputReport,
    required this.reportOutput,
    required this.sendFeatureReport,
    required this.getFeatureReport,
    required this.onBeforeClose,
    required this.onReleaseDevice,
  });

  final Future<int> Function(int reportId, Uint8List payload) writeOutputReport;
  final Future<Object?> Function(List<Object>) reportOutput;
  final Future<void> Function(int reportId, Uint8List payload)
      sendFeatureReport;
  final Future<Uint8List> Function(int reportId, int maxLength)
      getFeatureReport;
  final Future<void> Function() onBeforeClose;
  final Future<void> Function() onReleaseDevice;
}

/// Native `dart:ffi` implementation of [ALLBlueHidRuntime].
final class NativeHidRuntime
    implements
        ALLBlueHidRuntime,
        HidDiscoveryStateRuntime,
        HidNativeOpenRuntime {
  const NativeHidRuntime();

  @override
  Future<bool> isDiscovering() async => nativeHidIsDiscovering();

  @override
  Stream<bool> watchDiscoveryState() => nativeHidDiscoveryState();

  @override
  Future<List<ALLBlueHidInfo>> devices({HidDeviceFilter? filter}) async {
    AllblueHidNativeLibrary.instance;
    final all = await runHidListDevices();
    if (filter == null) {
      return List<ALLBlueHidInfo>.unmodifiable(all);
    }
    return List<ALLBlueHidInfo>.unmodifiable(all.where(filter));
  }

  @override
  Stream<ALLBlueHidInfo> discover({
    HidDeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    AllblueHidNativeLibrary.instance;
    return openHidDiscoveryStream(filter: filter, queueCapacity: queueCapacity);
  }

  @override
  Future<ALLBlueHidDevice> open(ALLBlueHidInfo info) {
    final key = info.path.isNotEmpty ? info.path : info.id;
    return openPath(key);
  }

  @override
  Future<ALLBlueHidDevice> openPath(String deviceIdOrPath) =>
      openSelected(deviceIdOrPath, null, null);

  @override
  Future<ALLBlueHidDevice> openSelected(
          String path, HidOpenRetry? retry, HidOpenCancelToken? token) =>
      withHidOpenControl(
          retry,
          token,
          (control) async => FfiALLBlueHidDevice.fromAddress(
              await openHidNative(control, path: path)));

  @override
  Future<ALLBlueHidDevice> openGrantedFd(int fd, int interfaceNumber,
          HidOpenRetry? retry, HidOpenCancelToken? token) =>
      withHidOpenControl(
          retry,
          token,
          (control) async => FfiALLBlueHidDevice.fromAddress(
              await openHidNative(control,
                  fd: fd, interfaceNumber: interfaceNumber)));
}

/// Native `dart:ffi` implementation of [ALLBlueHidDevice].
final class FfiALLBlueHidDevice
    implements HidOutputReportingDevice, Finalizable {
  FfiALLBlueHidDevice._({
    required Pointer<AllblueHidDevice> device,
    CustomHidHooks? customHooks,
  })  : _device = device,
        _customHooks = customHooks {
    if (customHooks == null) {
      _finalizer.attach(this, device.cast<Void>(), detach: this);
    }
  }

  factory FfiALLBlueHidDevice.fromAddress(
    int address, {
    CustomHidHooks? customHooks,
  }) {
    final ptr = Pointer<AllblueHidDevice>.fromAddress(address);
    if (ptr == nullptr) {
      throw const ALLBlueHidInternalException('Native HID handle is null');
    }
    return FfiALLBlueHidDevice._(device: ptr, customHooks: customHooks);
  }

  static final NativeFinalizer _finalizer = NativeFinalizer(
    AllblueHidNativeLibrary.instance.bindings.freeNative,
  );

  Pointer<AllblueHidDevice> _device;
  final CustomHidHooks? _customHooks;
  HidIoWorker? _readWorker;
  HidIoWorker? _writeWorker;
  final Set<HidReportWatcher> _watchers = <HidReportWatcher>{};

  bool _closing = false;
  bool _closed = false;
  Future<void>? _closeFuture;
  int _inFlightOps = 0;
  Completer<void>? _idleCompleter;

  Pointer<AllblueHidDevice> _requireOpen() {
    if (_closing || _closed || _device == nullptr) {
      throw const ALLBlueHidDisconnectedException('HID device is closed');
    }
    return _device;
  }

  Future<T> _trackOp<T>(
    Future<T> Function(Pointer<AllblueHidDevice> dev) action,
  ) async {
    final dev = _requireOpen();
    _inFlightOps++;
    try {
      return await action(dev);
    } finally {
      _inFlightOps--;
      if (_inFlightOps == 0) {
        final idle = _idleCompleter;
        if (idle != null && !idle.isCompleted) {
          idle.complete();
        }
      }
    }
  }

  @override
  Future<HidWriteReport> writeReport(int reportId, Uint8List payload,
      {void Function()? onSubmitted}) async {
    validateHidReportId(reportId);
    try {
      return await _trackOp((dev) => reportOutput(
          dev,
          reportId,
          payload,
          onSubmitted,
          _customHooks?.reportOutput ??
              (_writeWorker ??= HidIoWorker()).reportOutput));
    } on ALLBlueHidDisconnectedException catch (error) {
      return HidWriteReport(
          outcome: HidWriteOutcome.failure,
          confirmation: HidWriteConfirmation.driverAccepted,
          confirmedBytes: 0,
          submittedUnknownBytes: 0,
          unsubmittedBytes: payload.length,
          observesSubmission: false,
          error: error);
    }
  }

  @override
  Future<void> cancelWrites() async => cancelOutput(_requireOpen());

  @override
  Future<int> writeOutputReport(int reportId, Uint8List payload) {
    validateHidReportId(reportId);
    if (AllblueHidNativeLibrary.instance.library
        .providesSymbol('allblue_hid_prepare_output_write')) {
      return writeReport(reportId, payload).then((r) => r.writtenOrThrow());
    }
    return _trackOp((dev) async {
      final hooks = _customHooks;
      if (hooks != null) {
        return hooks.writeOutputReport(reportId, payload);
      }
      final worker = _writeWorker ??= HidIoWorker();
      return worker.writeOutputReport(dev.address, reportId, payload);
    });
  }

  @override
  Future<(int reportId, Uint8List data)> readInputReport({
    int maxBytes = 64,
    Duration timeout = const Duration(seconds: 5),
  }) {
    if (maxBytes < 0) {
      return Future<(int, Uint8List)>.error(
        const ALLBlueHidInvalidArgException('maxBytes must be non-negative'),
      );
    }
    if (timeout.isNegative) {
      return Future<(int, Uint8List)>.error(
        const ALLBlueHidInvalidArgException('timeout must be non-negative'),
      );
    }
    return _trackOp((dev) async {
      final worker = _readWorker ??= HidIoWorker();
      return worker.readInputReport(
        dev.address,
        maxBytes,
        timeout.inMilliseconds,
      );
    });
  }

  @override
  Future<void> sendFeatureReport(int reportId, Uint8List payload) {
    validateHidReportId(reportId);
    return _trackOp((dev) async {
      final hooks = _customHooks;
      if (hooks != null) {
        await hooks.sendFeatureReport(reportId, payload);
        return;
      }
      final worker = _writeWorker ??= HidIoWorker();
      await worker.sendFeatureReport(dev.address, reportId, payload);
    });
  }

  @override
  Future<Uint8List> getFeatureReport(int reportId, {int maxLength = 64}) {
    validateHidReportId(reportId);
    if (maxLength < 0) {
      return Future<Uint8List>.error(
        const ALLBlueHidInvalidArgException('maxLength must be non-negative'),
      );
    }
    return _trackOp((dev) async {
      final hooks = _customHooks;
      if (hooks != null) {
        return hooks.getFeatureReport(reportId, maxLength);
      }
      final worker = _writeWorker ??= HidIoWorker();
      return worker.getFeatureReport(dev.address, reportId, maxLength);
    });
  }

  @override
  Stream<HidInputReport> watchInputReports({int queueCapacity = 256}) {
    if (queueCapacity <= 0) {
      return Stream<HidInputReport>.error(
        const ALLBlueHidInvalidArgException('queueCapacity must be positive'),
      );
    }
    if (_closing || _closed || _device == nullptr) {
      return const Stream<HidInputReport>.empty();
    }
    late final HidReportWatcher watcher;
    watcher = HidReportWatcher(
      device: _device,
      queueCapacity: queueCapacity,
      onDisposed: _watchers.remove,
    );
    _watchers.add(watcher);
    return watcher.stream;
  }

  @override
  Future<void> clearReadBuffer() async {
    final dev = _requireOpen();
    final lib = AllblueHidNativeLibrary.instance;
    final status = lib.bindings.clearReadBuffer(dev);
    lib.checkStatus(status);
  }

  @override
  Future<void> close() => _closeFuture ??= _performClose();

  Future<void> _performClose() async {
    if (_closed) {
      return;
    }
    _closing = true;
    final dev = _device;

    final hooks = _customHooks;
    if (hooks != null) {
      await hooks.onBeforeClose();
    }

    for (final watcher in _watchers.toList()) {
      await watcher.close();
    }
    _watchers.clear();

    if (dev != nullptr) {
      try {
        await runHidClose(dev.address);
      } on ALLBlueHidException {
        // Continue deterministic cleanup even if already disconnected.
      }
    }

    if (_inFlightOps > 0) {
      final idle = _idleCompleter ??= Completer<void>();
      await idle.future;
    }

    await _readWorker?.dispose();
    _readWorker = null;
    await _writeWorker?.dispose();
    _writeWorker = null;

    _device = nullptr;
    _closed = true;
    if (hooks != null) {
      await hooks.onReleaseDevice();
    } else if (dev != nullptr) {
      _finalizer.detach(this);
      AllblueHidNativeLibrary.instance.bindings.free(dev);
    }
  }
}
