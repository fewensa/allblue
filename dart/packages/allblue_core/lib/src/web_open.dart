import 'dart:js_interop';

import 'exception.dart';
import 'open_retry.dart';

@JS('WeakSet')
extension type _Opening._(JSObject _) implements JSObject {
  external factory _Opening();
  external bool has(JSObject target);
  external void add(JSObject target);
  external bool delete(JSObject target);
}

final _opening = _Opening();

/// A nonabortable browser request retains its selected device until it settles.
Future<T> withSelectedWebDevice<T>(
    JSObject device, Future<T> Function() open) async {
  HostOpenScope.current?.check();
  if (_opening.has(device)) {
    throw const ALLBlueBusyException('Device open is still settling');
  }
  _opening.add(device);
  try {
    return await open();
  } finally {
    _opening.delete(device);
  }
}

extension type _Promise<T extends JSAny?>(JSPromise<T> _) {
  @JS('catch')
  external JSPromise<JSAny?> onRejected(JSFunction handler);
}

extension type _Error(JSObject _) implements JSObject {
  external String get name;
  external String get message;
}

/// Classify errors only from a physical acquisition of an already selected target.
Future<T> acquireWebDevice<T extends JSAny?>(JSPromise<T> Function() open,
    {Duration? timeout}) async {
  Future<T> attempt() async {
    Object? failure;
    final promise = open();
    final value = await _Promise(promise)
        .onRejected(((JSAny? reason) {
          if (reason.instanceOfString('Error') ||
              reason.instanceOfString('DOMException')) {
            final e = _Error(reason as JSObject);
            failure = switch (e.name) {
              'BusyError' =>
                TransientOpenFailure(ALLBlueBusyException(e.message)),
              'TimeoutError' =>
                TransientOpenFailure(ALLBlueTimeoutException(e.message)),
              'InvalidStateError' => ALLBlueBusyException(e.message),
              'NetworkError' => ALLBlueDisconnectedException(e.message),
              'NotFoundError' => ALLBlueNotFoundException(e.message),
              'AbortError' => ALLBlueCancelledException(e.message),
              'NotAllowedError' ||
              'SecurityError' =>
                ALLBluePermissionException(e.message),
              'NotSupportedError' => ALLBlueUnsupportedException(e.message),
              'TypeError' ||
              'RangeError' ||
              'SyntaxError' =>
                ALLBlueInvalidArgException(e.message),
              'DataError' => ALLBluePacketTooBigException(e.message),
              _ => ALLBlueIoException(e.message),
            };
          } else {
            failure =
                const ALLBlueIoException('Browser device acquisition failed');
          }
          return null;
        }).toJS)
        .toDart;
    final error = failure;
    if (error != null) throw error;
    return value as T;
  }

  final scope = HostOpenScope.current;
  if (scope != null) return scope.acquire(attempt, attemptTimeout: timeout);
  try {
    return await attempt();
  } on TransientOpenFailure catch (failure) {
    throw failure.cause;
  }
}
