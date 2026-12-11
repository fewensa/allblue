import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../connection_state.dart';
import '../device.dart';
import '../exception.dart';
import '../runtime.dart';
import '../transport.dart';
import 'bindings.dart';
import 'device_marshal.dart';
import 'library_loader.dart';
import 'open_control.dart';

const _watcherScratchCap = 4096;

/// Independent Track A Broadcast-Tee byte stream backed by `allblue_watcher_t`
/// and a `NativeCallable.listener` doorbell.
final class ChannelDataWatcher {
  ChannelDataWatcher({
    required this.channel,
    required this.queueCapacity,
    required this.onDisposed,
  }) {
    _controller = StreamController<Uint8List>(
      onListen: _start,
      onCancel: close,
    );
  }

  final Pointer<AllblueChannel> channel;
  final int queueCapacity;
  final void Function(ChannelDataWatcher watcher) onDisposed;

  late final StreamController<Uint8List> _controller;
  Pointer<AllblueWatcher> _watcher = nullptr;
  NativeCallable<AllblueDoorbellNative>? _doorbell;
  Pointer<Uint8> _scratchBuf = nullptr;
  Pointer<Size> _outRead = nullptr;
  bool _drainScheduled = false;
  bool _closed = false;

  Stream<Uint8List> get stream => _controller.stream;

  void _start() {
    if (_closed) {
      return;
    }
    final lib = AllblueNativeLibrary.instance;
    final doorbell = NativeCallable<AllblueDoorbellNative>.listener(
      _onDoorbell,
    );
    final outWatcher = calloc<Pointer<AllblueWatcher>>();
    try {
      final status = lib.bindings.watcherOpen(
        channel,
        queueCapacity,
        doorbell.nativeFunction,
        nullptr,
        outWatcher,
      );
      if (status != 0) {
        doorbell.close();
        final err = ALLBlueException.fromStatus(status, lib.lastErrorMessage());
        _closed = true;
        onDisposed(this);
        _controller.addError(err);
        unawaited(_controller.close());
        return;
      }
      _doorbell = doorbell;
      _watcher = outWatcher.value;
      _scratchBuf = calloc<Uint8>(_watcherScratchCap);
      _outRead = calloc<Size>();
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
    final bindings = AllblueNativeLibrary.instance.bindings;
    while (!_closed && _watcher != nullptr) {
      final status = bindings.watcherTryRead(
        _watcher,
        _scratchBuf,
        _watcherScratchCap,
        _outRead,
      );
      if (status != 0) {
        final lib = AllblueNativeLibrary.instance;
        final cause = lib.library.lookupFunction<
                Int32 Function(Pointer<AllblueChannel>),
                int Function(Pointer<AllblueChannel>)>(
            'allblue_channel_terminal_error')(channel);
        if (cause != 0) {
          _controller.addError(
            ALLBlueException.fromStatus(cause, lib.lastErrorMessage()),
          );
        }
        unawaited(close());
        return;
      }
      final count = _outRead.value;
      if (count == 0) {
        return;
      }
      final chunk = Uint8List.fromList(_scratchBuf.asTypedList(count));
      if (!_controller.isClosed) {
        _controller.add(chunk);
      }
    }
  }

  /// Releases native watcher first (draining doorbells), then closes callable.
  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    onDisposed(this);

    final watcher = _watcher;
    _watcher = nullptr;
    if (watcher != nullptr) {
      AllblueNativeLibrary.instance.bindings.watcherClose(watcher);
    }

    final doorbell = _doorbell;
    _doorbell = null;
    doorbell?.close();

    if (_scratchBuf != nullptr) {
      calloc.free(_scratchBuf);
      _scratchBuf = nullptr;
    }
    if (_outRead != nullptr) {
      calloc.free(_outRead);
      _outRead = nullptr;
    }

    if (!_controller.isClosed) {
      await _controller.close();
    }
  }
}

/// Connection state stream backed by `allblue_channel_watch_state` and a
/// `NativeCallable.listener` receiving `int32_t state` safely by value.
final class ChannelStateWatcher {
  ChannelStateWatcher({required this.channel, required this.onDisposed}) {
    _controller = StreamController<ConnectionState>(
      onListen: _start,
      onCancel: close,
    );
  }

  final Pointer<AllblueChannel> channel;
  final void Function(ChannelStateWatcher watcher) onDisposed;

  late final StreamController<ConnectionState> _controller;
  NativeCallable<AllblueWatchStateNative>? _callable;
  int? _watchId;
  bool _closed = false;
  bool _terminal = false;

  Stream<ConnectionState> get stream => _controller.stream;

  void _start() {
    if (_closed) {
      return;
    }
    final lib = AllblueNativeLibrary.instance;
    final callable = NativeCallable<AllblueWatchStateNative>.listener(_onState);
    final outWatchId = calloc<Uint64>();
    try {
      final status = lib.bindings.channelWatchState(
        channel,
        callable.nativeFunction,
        nullptr,
        outWatchId,
      );
      if (status != 0) {
        callable.close();
        final err = ALLBlueException.fromStatus(status, lib.lastErrorMessage());
        _closed = true;
        onDisposed(this);
        _controller.addError(err);
        unawaited(_controller.close());
        return;
      }
      _callable = callable;
      _watchId = outWatchId.value;
    } finally {
      calloc.free(outWatchId);
    }
  }

  void _onState(int rawState, Pointer<Void> _) {
    if (_closed || _controller.isClosed) {
      return;
    }
    final state = ConnectionState.fromCode(rawState);
    if (_terminal) return;
    if (state == ConnectionState.disconnected) _terminal = true;
    _controller.add(state);
  }

  void publishDisconnected() =>
      _onState(ConnectionState.disconnected.code, nullptr);

  /// Unwatches native callback first (draining in-flight calls), then closes.
  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    onDisposed(this);

    final watchId = _watchId;
    _watchId = null;
    if (watchId != null && channel != nullptr) {
      AllblueNativeLibrary.instance.bindings.channelUnwatch(channel, watchId);
    }

    final callable = _callable;
    _callable = null;
    callable?.close();

    if (!_controller.isClosed) {
      unawaited(_controller.close());
    }
  }
}

/// Opens a live discovery [Stream] using `allblue_discover_watcher_open` and a
/// `NativeCallable.listener` doorbell with Dart-side [filter] evaluation.
Stream<ALLBlueDevice> openDiscoveryStream({
  required Transport transport,
  bool interactive = false,
  DeviceFilter? filter,
  int queueCapacity = 256,
}) {
  Pointer<AllblueDiscoverWatcher> watcher = nullptr;
  NativeCallable<AllblueDoorbellNative>? doorbell;
  Pointer<Pointer<AllblueDeviceNative>> outDevice = nullptr;
  var closed = false;
  var drainScheduled = false;
  NativeOpenControl? startupControl;
  Future<void>? startup;

  late final StreamController<ALLBlueDevice> controller;

  Future<void> cleanup() async {
    if (closed) {
      return;
    }
    closed = true;
    startupControl?.cancel();
    final pending = startup;
    if (pending != null) await pending;
    final w = watcher;
    watcher = nullptr;
    if (w != nullptr) {
      final lib = AllblueNativeLibrary.instance;
      if (lib.usesOhosHost) {
        await _closeDiscoveryInIsolate(w.address);
      } else {
        lib.bindings.discoverWatcherClose(w);
      }
    }
    final bell = doorbell;
    doorbell = null;
    bell?.close();
    if (outDevice != nullptr) {
      calloc.free(outDevice);
      outDevice = nullptr;
    }
    if (!controller.isClosed) {
      await controller.close();
    }
  }

  void drain() {
    if (closed || watcher == nullptr) {
      return;
    }
    final lib = AllblueNativeLibrary.instance;
    while (!closed && watcher != nullptr) {
      outDevice.value = nullptr;
      final status = lib.bindings.discoverWatcherTryNext(watcher, outDevice);
      if (status != 0) {
        if (!controller.isClosed) {
          controller.addError(
            ALLBlueException.fromStatus(status, lib.lastErrorMessage()),
          );
        }
        unawaited(cleanup());
        return;
      }
      final devPtr = outDevice.value;
      if (devPtr == nullptr) {
        return;
      }
      final ALLBlueDevice device;
      try {
        device = marshalNativeDevice(devPtr);
      } finally {
        lib.bindings.devicesFree(devPtr, 1);
      }
      if (closed || controller.isClosed) {
        return;
      }
      if (filter == null || filter(device)) {
        controller.add(device);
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

  void failed(Object error, StackTrace stack) {
    if (closed) return;
    controller.addError(error, stack);
    unawaited(cleanup());
  }

  Future<void> startInIsolate(int bell) async {
    NativeOpenControl? control;
    try {
      control = NativeOpenControl.create();
      startupControl = control;
      final address = await _openDiscoveryInIsolate(
        interactive,
        transport.code,
        queueCapacity,
        control.address,
        bell,
      );
      watcher = Pointer.fromAddress(address);
      if (!closed) {
        outDevice = calloc<Pointer<AllblueDeviceNative>>();
        drain();
      }
    } catch (error, stack) {
      failed(error, stack);
    } finally {
      startupControl = null;
      control?.dispose();
    }
  }

  controller = StreamController<ALLBlueDevice>(
    onListen: () {
      if (closed) return;
      final lib = AllblueNativeLibrary.instance;
      final bell = NativeCallable<AllblueDoorbellNative>.listener(onDoorbell);
      doorbell = bell;
      if (interactive || lib.usesOhosHost) {
        startup = startInIsolate(bell.nativeFunction.address);
        return;
      }

      try {
        watcher = using((arena) {
          final out = arena<Pointer<AllblueDiscoverWatcher>>();
          lib.checkStatus(
            lib.bindings.discoverWatcherOpen(
              transport.code,
              queueCapacity,
              bell.nativeFunction,
              nullptr,
              out,
            ),
          );
          return out.value;
        });
        outDevice = calloc<Pointer<AllblueDeviceNative>>();
        drain();
      } catch (error, stack) {
        failed(error, stack);
      }
    },
    onCancel: cleanup,
  );

  return controller.stream;
}

Future<int> _openDiscoveryInIsolate(
  bool interactive,
  int transport,
  int capacity,
  int control,
  int doorbell,
) =>
    Isolate.run(() {
      final lib = AllblueNativeLibrary.instance;
      final dll = lib.library;
      const symbol = 'allblue_discover_watcher_open_with_access';
      if (!dll.providesSymbol(symbol)) {
        throw const ALLBlueUnsupportedException(
          'Native discovery with access options is unavailable',
        );
      }
      final open = dll.lookupFunction<
          Int32 Function(
            Int32,
            Size,
            Uint8,
            Pointer<Void>,
            Pointer<NativeFunction<AllblueDoorbellNative>>,
            Pointer<Void>,
            Pointer<Pointer<AllblueDiscoverWatcher>>,
          ),
          int Function(
            int,
            int,
            int,
            Pointer<Void>,
            Pointer<NativeFunction<AllblueDoorbellNative>>,
            Pointer<Void>,
            Pointer<Pointer<AllblueDiscoverWatcher>>,
          )>(symbol);
      return using((arena) {
        final out = arena<Pointer<AllblueDiscoverWatcher>>();
        lib.checkStatus(
          open(
            transport,
            capacity,
            interactive ? 1 : 0,
            Pointer.fromAddress(control),
            Pointer.fromAddress(doorbell),
            nullptr,
            out,
          ),
        );
        return out.value.address;
      });
    });

Future<void> _closeDiscoveryInIsolate(int address) => Isolate.run(() {
      AllblueNativeLibrary.instance.bindings.discoverWatcherClose(
        Pointer.fromAddress(address),
      );
    });
