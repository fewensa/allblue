import 'dart:async';
import 'dart:ffi';

import 'package:ffi/ffi.dart';

import '../exception.dart';
import '../net.dart';
import 'library_loader.dart';

final class _Watch extends Opaque {}

final class WifiStateWatches {
  final _listeners = <StreamController<WifiHotspotState>, void Function()>{};
  Timer? _timer;
  bool _closed = false;

  Stream<WifiHotspotState> watch(int Function() session) {
    final events = StreamController<WifiHotspotState>();
    void Function()? release;

    void stop() {
      release?.call();
      release = null;
      _listeners.remove(events);
      if (_listeners.isEmpty) {
        _timer?.cancel();
        _timer = null;
      }
    }

    events.onListen = () {
      if (_closed) {
        unawaited(events.close());
        return;
      }
      try {
        final lib = AllblueNativeLibrary.instance;
        final native = lib.library;
        if (!native.providesSymbol('allblue_wifi_session_watch_state')) {
          throw const ALLBlueUnsupportedException(
              'Native hotspot state observation is unavailable');
        }
        final open = native.lookupFunction<
            Int32 Function(Pointer<Void>, Pointer<Pointer<_Watch>>),
            int Function(Pointer<Void>,
                Pointer<Pointer<_Watch>>)>('allblue_wifi_session_watch_state');
        final next = native.lookupFunction<
            Int32 Function(Pointer<_Watch>, Uint32, Pointer<Int32>),
            int Function(Pointer<_Watch>, int,
                Pointer<Int32>)>('allblue_wifi_state_next');
        final free = native.lookupFunction<Void Function(Pointer<_Watch>),
            void Function(Pointer<_Watch>)>('allblue_wifi_state_free');
        final watch = using((arena) {
          final out = arena<Pointer<_Watch>>();
          lib.checkStatus(open(Pointer.fromAddress(session()), out));
          return out.value;
        });
        release = () => free(watch);

        void drain() {
          try {
            using((arena) {
              final state = arena<Int32>();
              while (!events.isPaused) {
                final status = next(watch, 0, state);
                if (status == ErrorCode.timeout.code) {
                  return;
                }
                lib.checkStatus(status);
                if (state.value < 0) {
                  stop();
                  unawaited(events.close());
                  return;
                }
                events.add(WifiHotspotState.values[state.value]);
              }
            });
          } catch (error, stack) {
            stop();
            events.addError(error, stack);
            unawaited(events.close());
          }
        }

        _listeners[events] = drain;
        _timer ??= Timer.periodic(const Duration(milliseconds: 25), (_) {
          for (final read in _listeners.values.toList()) {
            read();
          }
        });
        drain();
      } catch (error, stack) {
        stop();
        events.addError(error, stack);
        unawaited(events.close());
      }
    };
    events.onCancel = stop;
    return events.stream.where((_) => !_closed);
  }

  void close() {
    _closed = true;
    for (final events in _listeners.keys.toList()) {
      // The next nonblocking read must not run while the session is closing.
      events.onCancel?.call();
      unawaited(events.close());
    }
  }
}
