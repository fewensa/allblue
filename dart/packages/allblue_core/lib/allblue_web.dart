/// Browser promise conversions for the ALLBlue web transports.
library;

import 'dart:js_interop';

import 'src/exception.dart';

extension type _Promise<T extends JSAny?>(JSPromise<T> _) {
  @JS('catch')
  external JSPromise<JSAny?> onRejected(JSFunction handler);
}

extension type _DomException(JSObject _) implements JSObject {
  external String get name;
  external String get message;
}

extension ALLBlueWebPromise<T extends JSAny?> on JSPromise<T> {
  /// Converts an aborted browser operation to its SDK exception.
  Future<T> get toALLBlueFuture async {
    String? cancelled;
    final value = await _Promise(this).onRejected(((JSAny? reason) {
      if (reason.instanceOfString('DOMException')) {
        final error = _DomException(reason as JSObject);
        if (error.name == 'AbortError') {
          cancelled = error.message;
          return null;
        }
      }
      return this;
    }).toJS).toDart;
    if (cancelled != null) throw ALLBlueCancelledException(cancelled!);
    return value as T;
  }
}
