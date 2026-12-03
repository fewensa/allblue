@TestOn('browser')
library;

import 'dart:js_interop';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/allblue_web.dart';
import 'package:test/test.dart';

@JS('DOMException')
extension type _DomException._(JSObject _) implements JSObject {
  external factory _DomException(String message, String name);
}

@JS('Promise.reject')
external JSPromise<JSAny?> _reject(JSAny reason);

void main() {
  test('an aborted browser call preserves its message and status', () async {
    await expectLater(_reject(_DomException('Stopped', 'AbortError')).toALLBlueFuture,
        throwsA(isA<ALLBlueCancelledException>()
            .having((e) => e.code.code, 'status', -11)
            .having((e) => e.message, 'message', 'Stopped')));
  });
}
