import 'dart:async';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../hid_exception.dart';
import '../hid_info.dart';
import 'hid_bindings.dart';
import 'hid_library_loader.dart';
import 'hid_marshal.dart';
import 'native_port.dart';

const _initialScratchCap = 4096;
const _maxScratchCap = 65536;

/// Independent Track A Broadcast-Tee input report stream backed by
/// `allblue_hid_watcher_open` and a native port doorbell.
final class HidReportWatcher {
  HidReportWatcher({
    required this.device,
    required this.queueCapacity,
    required this.onDisposed,
  }) {
    _controller = StreamController<HidInputReport>(
      onListen: _start,
      onCancel: close,
    );
  }

  final Pointer<AllblueHidDevice> device;
  final int queueCapacity;
  final void Function(HidReportWatcher watcher) onDisposed;

  late final StreamController<HidInputReport> _controller;
  Pointer<AllblueHidWatcher> _watcher = nullptr;
  NativePort? _doorbell;
  int _scratchCap = _initialScratchCap;
  bool _drainScheduled = false;
  bool _closed = false;

  Stream<HidInputReport> get stream => _controller.stream;

  void _start() {
    if (_closed) {
      return;
    }
    final lib = AllblueHidNativeLibrary.instance;
    final doorbell = NativePort.listen(lib.library, _onDoorbell);
    final outWatcher = calloc<Pointer<AllblueHidWatcher>>();
    try {
      final status = lib.library.lookupFunction<
          Int32 Function(Pointer<AllblueHidDevice>, Size, Pointer<Void>,
              Pointer<Pointer<AllblueHidWatcher>>),
          int Function(Pointer<AllblueHidDevice>, int, Pointer<Void>,
              Pointer<Pointer<AllblueHidWatcher>>)>('allblue_hid_dart_watch')(
        device,
        queueCapacity,
        doorbell.context,
        outWatcher,
      );
      if (status != 0) {
        doorbell.close();
        final err = ALLBlueHidException.fromStatus(
          status,
          lib.lastErrorMessage(),
        );
        _closed = true;
        onDisposed(this);
        _controller.addError(err);
        unawaited(_controller.close());
        return;
      }
      _doorbell = doorbell;
      _watcher = outWatcher.value;
      _drain();
    } finally {
      calloc.free(outWatcher);
    }
  }

  void _onDoorbell(int _) {
    if (_closed || _drainScheduled) {
      return;
    }
    _drainScheduled = true;
    scheduleMicrotask(() {
      _drainScheduled = false;
      _drain();
    });
  }

  void _drain() => using((arena) {
        if (_closed || _watcher == nullptr) {
          return;
        }
        final lib = AllblueHidNativeLibrary.instance;
        final outReportId = arena<Uint8>();
        var scratch = arena<Uint8>(_scratchCap);
        final outLen = arena<Size>();
        while (!_closed && _watcher != nullptr) {
          final status = lib.bindings.watcherTryRead(
            _watcher,
            outReportId,
            scratch,
            _scratchCap,
            outLen,
          );
          if (status == HidErrorCode.timeout.code) {
            // Queue is currently empty; await next doorbell wakeup.
            return;
          }
          if (status == HidErrorCode.packetTooBig.code &&
              _scratchCap < _maxScratchCap) {
            final nextCap =
                (_scratchCap * 2).clamp(_initialScratchCap, _maxScratchCap);
            scratch = arena<Uint8>(nextCap);
            _scratchCap = nextCap;
            continue;
          }
          if (status != 0) {
            unawaited(close());
            return;
          }
          final reportId = outReportId.value;
          final len = outLen.value;
          final payload = len == 0
              ? Uint8List(0)
              : Uint8List.fromList(scratch.asTypedList(len));
          if (!_controller.isClosed) {
            _controller.add(HidInputReport(reportId: reportId, data: payload));
          }
        }
      });

  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    onDisposed(this);

    _watcher = nullptr;

    final doorbell = _doorbell;
    _doorbell = null;
    doorbell?.close();

    if (!_controller.isClosed) {
      await _controller.close();
    }
  }
}

/// Opens a live HID discovery [Stream] backed by
/// `allblue_hid_discover_watcher_open` and Dart-side [filter] evaluation.
Stream<ALLBlueHidInfo> openHidDiscoveryStream({
  HidDeviceFilter? filter,
  int queueCapacity = 256,
}) {
  Pointer<AllblueHidDiscoverWatcher> watcher = nullptr;
  NativePort? doorbell;
  var closed = false;
  var drainScheduled = false;

  late final StreamController<ALLBlueHidInfo> controller;

  Future<void> cleanup() async {
    if (closed) {
      return;
    }
    closed = true;
    watcher = nullptr;
    final bell = doorbell;
    doorbell = null;
    bell?.close();
    if (!controller.isClosed) {
      unawaited(controller.close());
    }
  }

  void drain() => using((arena) {
        final outInfo = arena<Pointer<AllblueHidInfoNative>>();
        if (closed || watcher == nullptr) {
          return;
        }
        final lib = AllblueHidNativeLibrary.instance;
        while (!closed && watcher != nullptr) {
          outInfo.value = nullptr;
          final status = lib.bindings.discoverWatcherTryNext(watcher, outInfo);
          if (status != 0) {
            if (!controller.isClosed) {
              controller.addError(
                ALLBlueHidException.fromStatus(status, lib.lastErrorMessage()),
              );
            }
            unawaited(cleanup());
            return;
          }
          final infoPtr = outInfo.value;
          if (infoPtr == nullptr) {
            return;
          }
          final ALLBlueHidInfo info;
          try {
            info = marshalNativeHidInfo(infoPtr.ref);
          } finally {
            lib.bindings.devicesFree(infoPtr, 1);
          }
          if (closed || controller.isClosed) {
            return;
          }
          if (filter == null || filter(info)) {
            controller.add(info);
          }
        }
      });

  void onDoorbell(int _) {
    if (closed || drainScheduled) {
      return;
    }
    drainScheduled = true;
    scheduleMicrotask(() {
      drainScheduled = false;
      drain();
    });
  }

  controller = StreamController<ALLBlueHidInfo>(
    onListen: () {
      if (closed) {
        return;
      }
      final lib = AllblueHidNativeLibrary.instance;
      final bell = NativePort.listen(lib.library, onDoorbell);
      final outWatcher = calloc<Pointer<AllblueHidDiscoverWatcher>>();
      try {
        final status = lib.library.lookupFunction<
                Int32 Function(Size, Pointer<Void>,
                    Pointer<Pointer<AllblueHidDiscoverWatcher>>),
                int Function(int, Pointer<Void>,
                    Pointer<Pointer<AllblueHidDiscoverWatcher>>)>(
            'allblue_hid_dart_discovery')(
          queueCapacity,
          bell.context,
          outWatcher,
        );
        if (status != 0) {
          bell.close();
          closed = true;
          controller.addError(
            ALLBlueHidException.fromStatus(status, lib.lastErrorMessage()),
          );
          unawaited(controller.close());
          return;
        }
        doorbell = bell;
        watcher = outWatcher.value;
        drain();
      } finally {
        calloc.free(outWatcher);
      }
    },
    onCancel: cleanup,
  );

  return controller.stream;
}
