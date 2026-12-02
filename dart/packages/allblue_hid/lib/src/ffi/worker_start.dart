import 'dart:async';
import 'dart:isolate';

import '../hid_exception.dart';

/// The VM sends null on exit and a pair of diagnostic strings on an uncaught error.
ALLBlueHidInternalException? workerFailure(Object? message) {
  if (message == null) {
    return const ALLBlueHidInternalException('Native worker exited');
  }
  if (message is List &&
      message.length == 2 &&
      message[0] is String &&
      message[1] is String) {
    return ALLBlueHidInternalException('Native worker failed: ${message[0]}');
  }
  return null;
}

Future<R> startWorker<T, R>(void Function(T) entry, T argument, String name,
    SendPort events, Completer<R> ready) async {
  await Future.wait<Object?>([
    Isolate.spawn(entry, argument,
        debugName: name, onError: events, onExit: events),
    ready.future,
  ], eagerError: true);
  return ready.future;
}
