import 'dart:async';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../hid_exception.dart';
import '../hid_info.dart';
import 'hid_bindings.dart';
import 'hid_library_loader.dart';
import 'hid_marshal.dart';

const _initialScratchCap = 4096;
const _maxScratchCap = 65536;

/// Independent Track A Broadcast-Tee input report stream backed by
/// `allblue_hid_watcher_open` and a `NativeCallable.listener` doorbell.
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
  NativeCallable<AllblueHidDoorbellNative>? _doorbell;
  Pointer<Uint8> _outReportId = nullptr;
  Pointer<Uint8> _scratchBuf = nullptr;
  int _scratchCap = 0;
  Pointer<Size> _outLen = nullptr;
  bool _drainScheduled = false;
  bool _closed = false;

  Stream<HidInputReport> get stream => _controller.stream;

  void _start() {
    if (_closed) {
      return;
    }
    final lib = AllblueHidNativeLibrary.instance;
    final doorbell = NativeCallable<AllblueHidDoorbellNative>.listener(
      _onDoorbell,
    );
    final outWatcher = calloc<Pointer<AllblueHidWatcher>>();
    try {
      final status = lib.bindings.watcherOpen(
        device,
        queueCapacity,
        doorbell.nativeFunction,
        nullptr,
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
      _outReportId = calloc<Uint8>();
      _scratchCap = _initialScratchCap;
      _scratchBuf = calloc<Uint8>(_scratchCap);
      _outLen = calloc<Size>();
      _drain();
    } finally {
      calloc.free(outWatcher);
    }
  }

  void _onDoorbell(Pointer<Void> _) {
    if (_closed || _drainScheduled) {
      return;
    }
    _drainScheduled = true;
    scheduleMicrotask(() {
      _drainScheduled = false;
      _drain();
    });
  }

  void _drain() {
    if (_closed || _watcher == nullptr) {
      return;
    }
    final lib = AllblueHidNativeLibrary.instance;
    while (!_closed && _watcher != nullptr) {
      final status = lib.bindings.watcherTryRead(
        _watcher,
        _outReportId,
        _scratchBuf,
        _scratchCap,
        _outLen,
      );
      if (status == HidErrorCode.timeout.code) {
        // Queue is currently empty; await next doorbell wakeup.
        return;
      }
      if (status == HidErrorCode.packetTooBig.code &&
          _scratchCap < _maxScratchCap) {
        final nextCap =
            (_scratchCap * 2).clamp(_initialScratchCap, _maxScratchCap);
        calloc.free(_scratchBuf);
        _scratchBuf = calloc<Uint8>(nextCap);
        _scratchCap = nextCap;
        continue;
      }
      if (status != 0) {
        unawaited(close());
        return;
      }
      final reportId = _outReportId.value;
      final len = _outLen.value;
      final payload = len == 0
          ? Uint8List(0)
          : Uint8List.fromList(_scratchBuf.asTypedList(len));
      if (!_controller.isClosed) {
        _controller.add(HidInputReport(reportId: reportId, data: payload));
      }
    }
  }

  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    onDisposed(this);

    final watcher = _watcher;
    _watcher = nullptr;
    if (watcher != nullptr) {
      AllblueHidNativeLibrary.instance.bindings.watcherClose(watcher);
    }

    final doorbell = _doorbell;
    _doorbell = null;
    doorbell?.close();

    if (_outReportId != nullptr) {
      calloc.free(_outReportId);
      _outReportId = nullptr;
    }
    if (_scratchBuf != nullptr) {
      calloc.free(_scratchBuf);
      _scratchBuf = nullptr;
    }
    if (_outLen != nullptr) {
      calloc.free(_outLen);
      _outLen = nullptr;
    }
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
  NativeCallable<AllblueHidDoorbellNative>? doorbell;
  Pointer<Pointer<AllblueHidInfoNative>> outInfo = nullptr;
  var closed = false;
  var drainScheduled = false;

  late final StreamController<ALLBlueHidInfo> controller;

  Future<void> cleanup() async {
    if (closed) {
      return;
    }
    closed = true;
    final w = watcher;
    watcher = nullptr;
    if (w != nullptr) {
      AllblueHidNativeLibrary.instance.bindings.discoverWatcherClose(w);
    }
    final bell = doorbell;
    doorbell = null;
    bell?.close();
    if (outInfo != nullptr) {
      calloc.free(outInfo);
      outInfo = nullptr;
    }
    if (!controller.isClosed) {
      unawaited(controller.close());
    }
  }

  void drain() {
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
  }

  void onDoorbell(Pointer<Void> _) {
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
      final bell =
          NativeCallable<AllblueHidDoorbellNative>.listener(onDoorbell);
      final outWatcher = calloc<Pointer<AllblueHidDiscoverWatcher>>();
      try {
        final status = lib.bindings.discoverWatcherOpen(
          queueCapacity,
          bell.nativeFunction,
          nullptr,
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
        outInfo = calloc<Pointer<AllblueHidInfoNative>>();
        drain();
      } finally {
        calloc.free(outWatcher);
      }
    },
    onCancel: cleanup,
  );

  return controller.stream;
}
