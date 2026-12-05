import 'dart:async';

import '../hid_info.dart';

/// The standalone HID package shares one host monitor across discovery leases.
final class WebHidDiscovery {
  final _changes = StreamController<bool>.broadcast(sync: true);
  _HidScan? _monitor;
  int _started = 0;
  bool get active => _started > 0;

  Stream<bool> watch() => Stream.multi((events) {
        events.add(active);
        final sub = _changes.stream.listen(events.add);
        events.onCancel = sub.cancel;
      });

  Stream<ALLBlueHidInfo> discover(Stream<ALLBlueHidInfo> Function() start) =>
      Stream.multi((events) {
        var scan = _monitor;
        if (scan == null) {
          scan = _HidScan();
          final current = _monitor = scan;
          current.clients.add(events);
          try {
            current.source = start().listen((device) {
              for (final client in current.clients) {
                client.add(device);
              }
            },
                onError: (Object error, StackTrace stack) =>
                    unawaited(_finish(current, error, stack)),
                onDone: () => unawaited(_finish(current)));
            if (_started++ == 0) _changes.add(true);
          } catch (error, stack) {
            unawaited(_finish(current, error, stack));
          }
        } else {
          scan.clients.add(events);
        }
        final attached = scan;
        events.onCancel = () async {
          attached.clients.remove(events);
          if (attached.clients.isEmpty) await _finish(attached);
        };
      });

  Future<void> _finish(_HidScan scan,
      [Object? error, StackTrace? stack]) async {
    if (!identical(_monitor, scan)) return;
    _monitor = null;
    final wasStarted = scan.source != null;
    try {
      await scan.cancel();
    } finally {
      if (wasStarted && --_started == 0) _changes.add(false);
      for (final client in scan.clients) {
        if (error != null) client.addError(error, stack);
        unawaited(client.close());
      }
    }
  }
}

final class _HidScan {
  final clients = <MultiStreamController<ALLBlueHidInfo>>{};
  StreamSubscription<ALLBlueHidInfo>? source;

  Future<void>? cancel() => source?.cancel();
}
