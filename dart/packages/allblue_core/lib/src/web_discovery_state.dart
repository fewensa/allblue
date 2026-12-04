import 'dart:async';

import 'device.dart';
import 'transport.dart';

/// Shares browser event listeners and observes their actual lifetimes.
final class WebDiscoveryState {
  final _sessions = <Transport, _Monitor>{};
  final _active = <Transport, int>{};
  final _changes = StreamController<Transport>.broadcast(sync: true);

  bool isActive(Transport transport) => transport == Transport.all
      ? _active.isNotEmpty
      : _active.containsKey(transport);

  Stream<bool> watch(Transport transport) {
    final events = StreamController<bool>();
    StreamSubscription<Transport>? subscription;
    events.onListen = () {
      var last = isActive(transport);
      events.add(last);
      subscription = _changes.stream.listen((changed) {
        if (transport != Transport.all && changed != transport) return;
        final current = isActive(transport);
        if (current != last) {
          last = current;
          events.add(current);
        }
      });
    };
    events.onCancel = () async {
      await subscription?.cancel();
      unawaited(events.close());
    };
    return events.stream;
  }

  /// Tracks an actual discovery operation, including overlapping teardown.
  void Function() begin(Transport transport) {
    _active.update(transport, (n) => n + 1, ifAbsent: () => 1);
    _changes.add(transport);
    var stopped = false;
    return () {
      if (stopped) return;
      stopped = true;
      final n = _active[transport]!;
      if (n == 1) {
        _active.remove(transport);
      } else {
        _active[transport] = n - 1;
      }
      _changes.add(transport);
    };
  }

  Stream<ALLBlueDevice> monitor(
      Transport transport, Stream<ALLBlueDevice> Function() start, {bool trackOnListen = true}) {
    final output = StreamController<ALLBlueDevice>();
    _Monitor? attached;
    output.onListen = () {
      final current = _sessions[transport];
      if (current != null) {
        attached = current;
        current.clients.add(output);
        return;
      }
      final session = _Monitor();
      attached = session;
      session.clients.add(output);
      _sessions[transport] = session;

      Future<void> finish([Object? error, StackTrace? stack]) async {
        if (!identical(_sessions[transport], session)) return;
        _sessions.remove(transport);
        try {
          await session.cancel();
        } finally {
          session.end?.call();
          for (final client in session.clients) {
            if (error != null) client.addError(error, stack);
            unawaited(client.close());
          }
        }
      }

      try {
        session.source = start().listen((device) {
          for (final client in session.clients) {
            client.add(device);
          }
        },
            onError: (Object error, StackTrace stack) =>
                unawaited(finish(error, stack)),
            onDone: () => unawaited(finish()));
        if (trackOnListen) session.end = begin(transport);
      } catch (error, stack) {
        unawaited(finish(error, stack));
      }
    };
    output.onCancel = () async {
      final session = attached;
      if (session == null) return;
      session.clients.remove(output);
      if (session.clients.isNotEmpty ||
          !identical(_sessions[transport], session)) {
        return;
      }
      _sessions.remove(transport);
      try {
        await session.cancel();
      } finally {
        session.end?.call();
      }
    };
    return output.stream;
  }
}

final class _Monitor {
  final clients = <StreamController<ALLBlueDevice>>{};
  StreamSubscription<ALLBlueDevice>? source;
  void Function()? end;
  Future<void> cancel() async => source?.cancel();
}
