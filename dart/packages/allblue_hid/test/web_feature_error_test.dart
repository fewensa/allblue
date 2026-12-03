@TestOn('js')
library;

import 'dart:js_interop';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:allblue_hid/src/web/web_hid_interop.dart';
import 'package:test/test.dart';

@JS('DOMException')
extension type _DomException._(JSObject _) implements JSObject {
  external factory _DomException(String message, String name);
}

@JS('Promise.reject')
external JSPromise<JSAny?> _reject(JSAny reason);

void main() {
  test(
      'unsupported WebHID feature reports retain the SDK status and diagnostic',
      () async {
    final reason = _DomException('Feature unavailable', 'NotSupportedError');
    await expectLater(
        webHidFeatureResult(_reject(reason)),
        throwsA(
          isA<ALLBlueHidUnsupportedException>()
              .having((e) => e.code.code, 'status', -7)
              .having((e) => e.message, 'message', 'Feature unavailable'),
        ));
  });

  test('aborted reports expose the cancellation status', () async {
    await expectLater(
        webHidFeatureResult(_reject(_DomException('Stopped', 'AbortError'))),
        throwsA(isA<ALLBlueHidCancelledException>()
            .having((e) => e.code.code, 'status', -11)));
  });

  test('other feature failures propagate the original promise rejection',
      () async {
    final reason = _DomException('Disconnected', 'NetworkError');
    final promise = _reject(reason);
    Object? original;
    try {
      await promise.toDart;
    } catch (error) {
      original = error;
    }
    await expectLater(webHidFeatureResult(promise), throwsA(same(original)));
  });
}
