import 'dart:async';
import 'dart:ffi';

import 'package:ffi/ffi.dart';

import '../exception.dart';
import '../transport.dart';
import 'library_loader.dart';

final class _Watcher extends Opaque {}

bool nativeIsDiscovering(Transport transport) {
  final lib = AllblueNativeLibrary.instance;
  if (!lib.library.providesSymbol('allblue_is_discovering')) {
    throw const ALLBlueUnsupportedException(
        'Native discovery activity is unavailable');
  }
  final snapshot = lib.library.lookupFunction<
      Int32 Function(Int32, Pointer<Uint8>),
      int Function(int, Pointer<Uint8>)>('allblue_is_discovering');
  return using((arena) {
    final value = arena<Uint8>();
    lib.checkStatus(snapshot(transport.code, value));
    return value.value != 0;
  });
}

Stream<bool> nativeDiscoveryState(Transport transport) {
  final events = StreamController<bool>();
  Timer? timer;
  void Function()? release;
  void close() {
    timer?.cancel();
    release?.call();
    release = null;
  }

  events.onListen = () {
    try {
      final lib = AllblueNativeLibrary.instance;
      if (!lib.library.providesSymbol('allblue_watch_discovery_state')) {
        throw const ALLBlueUnsupportedException(
            'Native discovery activity is unavailable');
      }
      final watch = lib.library.lookupFunction<
          Int32 Function(Int32, Pointer<Pointer<_Watcher>>),
          int Function(int,
              Pointer<Pointer<_Watcher>>)>('allblue_watch_discovery_state');
      final next = lib.library.lookupFunction<
          Int32 Function(Pointer<_Watcher>, Uint8, Pointer<Int32>),
          int Function(Pointer<_Watcher>, int,
              Pointer<Int32>)>('allblue_discovery_state_next');
      final stop = lib.library.lookupFunction<Void Function(Pointer<_Watcher>),
          void Function(Pointer<_Watcher>)>('allblue_discovery_state_stop');
      final free = lib.library.lookupFunction<Void Function(Pointer<_Watcher>),
          void Function(Pointer<_Watcher>)>('allblue_discovery_state_free');
      final value = calloc<Int32>();
      release = () => calloc.free(value);
      final watcher = using((arena) {
        final out = arena<Pointer<_Watcher>>();
        lib.checkStatus(watch(transport.code, out));
        return out.value;
      });
      release = () {
        stop(watcher);
        free(watcher);
        calloc.free(value);
      };

      void drain() {
        try {
          while (!events.isPaused) {
            lib.checkStatus(next(watcher, 0, value));
            if (value.value == -1) return;
            events.add(value.value != 0);
          }
        } catch (error, stack) {
          close();
          events.addError(error, stack);
          unawaited(events.close());
        }
      }

      timer = Timer.periodic(const Duration(milliseconds: 20), (_) => drain());
      drain();
    } catch (error, stack) {
      close();
      events.addError(error, stack);
      unawaited(events.close());
    }
  };
  events.onCancel = close;
  return events.stream;
}
