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
import 'native_port.dart';
import 'open_control.dart';

const _watcherScratchCap = 4096;

/// Independent Track A Broadcast-Tee byte stream backed by `allblue_watcher_t`
/// and a native port doorbell.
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
  NativePort? _doorbell;
  bool _drainScheduled = false;
  bool _closed = false;

  Stream<Uint8List> get stream => _controller.stream;

  void _start() {
    if (_closed) {
      return;
    }
    final lib = AllblueNativeLibrary.instance;
    final doorbell = NativePort.listen(lib.library, _onDoorbell);
    final outWatcher = calloc<Pointer<AllblueWatcher>>();
    try {
      final status = lib.library.lookupFunction<
          Int32 Function(Pointer<AllblueChannel>, Size, Pointer<Void>,
              Pointer<Pointer<AllblueWatcher>>),
          int Function(Pointer<AllblueChannel>, int, Pointer<Void>,
              Pointer<Pointer<AllblueWatcher>>)>('allblue_dart_watch')(
        channel,
        queueCapacity,
        doorbell.context,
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
        final bindings = AllblueNativeLibrary.instance.bindings;
        final scratch = arena<Uint8>(_watcherScratchCap);
        final outRead = arena<Size>();
        while (!_closed && _watcher != nullptr) {
          final status = bindings.watcherTryRead(
            _watcher,
            scratch,
            _watcherScratchCap,
            outRead,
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
          final count = outRead.value;
          if (count == 0) {
            return;
          }
          final chunk = Uint8List.fromList(scratch.asTypedList(count));
          if (!_controller.isClosed) {
            _controller.add(chunk);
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

/// Connection state stream backed by `allblue_channel_watch_state` and a
/// native port receiving the state by value.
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
  NativePort? _callable;
  bool _closed = false;
  bool _terminal = false;

  Stream<ConnectionState> get stream => _controller.stream;

  void _start() {
    if (_closed) {
      return;
    }
    final lib = AllblueNativeLibrary.instance;
    final callable = NativePort.listen(lib.library, _onState);
    final status = callable.subscriptions(channel.cast());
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
  }

  void _onState(int rawState) {
    if (_closed || _controller.isClosed) {
      return;
    }
    final state = ConnectionState.fromCode(rawState);
    if (_terminal) return;
    if (state == ConnectionState.disconnected) _terminal = true;
    _controller.add(state);
  }

  void publishDisconnected() => _onState(ConnectionState.disconnected.code);

  /// Unwatches native callback first (draining in-flight calls), then closes.
  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    onDisposed(this);

    final callable = _callable;
    _callable = null;
    callable?.close();

    if (!_controller.isClosed) {
      unawaited(_controller.close());
    }
  }
}

/// Opens a live discovery [Stream] using `allblue_discover_watcher_open` and a
/// native port doorbell with Dart-side [filter] evaluation.
Stream<ALLBlueDevice> openDiscoveryStream({
  required Transport transport,
  bool interactive = false,
  DeviceFilter? filter,
  int queueCapacity = 256,
}) {
  Pointer<AllblueDiscoverWatcher> watcher = nullptr;
  NativePort? doorbell;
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
    watcher = nullptr;
    final bell = doorbell;
    doorbell = null;
    if (bell != null && AllblueNativeLibrary.instance.usesOhosHost) {
      await bell.closeInWorker();
    } else {
      bell?.close();
    }
    if (!controller.isClosed) {
      await controller.close();
    }
  }

  void drain() => using((arena) {
        final outDevice = arena<Pointer<AllblueDeviceNative>>();
        if (closed || watcher == nullptr) {
          return;
        }
        final lib = AllblueNativeLibrary.instance;
        while (!closed && watcher != nullptr) {
          outDevice.value = nullptr;
          final status =
              lib.bindings.discoverWatcherTryNext(watcher, outDevice);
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

  void failed(Object error, StackTrace stack) {
    if (closed) return;
    controller.addError(error, stack);
    unawaited(cleanup());
  }

  Future<void> startInIsolate() async {
    NativeOpenControl? control;
    try {
      control = NativeOpenControl.create();
      startupControl = control;
      final address = await _openDiscoveryInIsolate(
        interactive,
        transport.code,
        queueCapacity,
        control.address,
        doorbell!.context.address,
      );
      watcher = Pointer.fromAddress(address);
      if (!closed) {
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
      final bell = NativePort.listen(lib.library, onDoorbell);
      doorbell = bell;
      if (interactive || lib.usesOhosHost) {
        startup = startInIsolate();
        return;
      }

      try {
        watcher = Pointer.fromAddress(_openDiscovery(
            false, transport.code, queueCapacity, 0, bell.context.address));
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
  int context,
) =>
    Isolate.run(() =>
        _openDiscovery(interactive, transport, capacity, control, context));

int _openDiscovery(
    bool interactive, int transport, int capacity, int control, int context) {
  final lib = AllblueNativeLibrary.instance;
  final dll = lib.library;
  const symbol = 'allblue_dart_discovery';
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
        Pointer<Void>,
        Pointer<Pointer<AllblueDiscoverWatcher>>,
      ),
      int Function(
        int,
        int,
        int,
        Pointer<Void>,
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
        Pointer.fromAddress(context),
        out,
      ),
    );
    return out.value.address;
  });
}
