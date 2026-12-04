@TestOn('browser')
library;

import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:test/test.dart';

import 'discovery_state_browser_test.dart' show replaceHid;

@JS('DOMException')
extension type _DomException._(JSObject _) implements JSObject {
  external factory _DomException(String message, String name);
}

@JS('Promise.reject')
external JSPromise<JSAny?> _reject(JSAny reason);

const retry = HidOpenRetry(
    maxAttempts: 2,
    delay: Duration(milliseconds: 5),
    timeout: Duration(seconds: 2));

void main() {
  late JSObject device;
  late ALLBlueHidInfo selected;
  late JSPromise<JSAny?> Function() acquire;
  late int opens, closes, reads;
  setUp(() async {
    opens = closes = reads = 0;
    device = JSObject();
    device['vendorId'] = 1.toJS;
    device['productId'] = 2.toJS;
    device['productName'] = 'fixture'.toJS;
    device['collections'] = <JSObject>[].toJS;
    device['opened'] = false.toJS;
    device['open'] = (() {
      opens++;
      return acquire();
    }).toJS;
    device['close'] = (() {
      closes++;
      device['opened'] = false.toJS;
      return Future<JSAny?>.value(null).toJS;
    }).toJS;
    device['addEventListener'] = ((JSString kind, JSFunction cb) {}).toJS;
    device['removeEventListener'] = ((JSString kind, JSFunction cb) {}).toJS;
    final host = JSObject();
    host['getDevices'] = (() {
      reads++;
      return Future.value([device].toJS).toJS;
    }).toJS;
    replaceHid(host);
    selected = (await ALLBlueHidDevice.devices()).single;
  });

  test('retry acquires only the selected object and closes the device',
      () async {
    acquire = () {
      if (opens == 1) return _reject(_DomException('busy', 'BusyError'));
      device['opened'] = true.toJS;
      return Future<JSAny?>.value(null).toJS;
    };
    final hid = await ALLBlueHidDevice.open(selected, retry: retry);
    expect(opens, 2);
    expect(reads, 1);
    await hid.close();
    expect(closes, 1);
  });

  test('terminal denial, one-attempt default and total timeout during delay',
      () async {
    acquire = () => _reject(_DomException('denied', 'NotAllowedError'));
    await expectLater(ALLBlueHidDevice.openPath(selected.path, retry: retry),
        throwsA(isA<ALLBlueHidPermissionException>()));
    expect(opens, 1);
    acquire = () => _reject(_DomException('busy', 'BusyError'));
    await expectLater(ALLBlueHidDevice.open(selected),
        throwsA(isA<ALLBlueHidBusyException>()));
    expect(opens, 2);
    await expectLater(
        ALLBlueHidDevice.open(selected,
            retry: const HidOpenRetry(
                maxAttempts: 2,
                delay: Duration(seconds: 1),
                timeout: Duration(milliseconds: 30))),
        throwsA(isA<ALLBlueHidTimeoutException>()));
    expect(opens, 3);
  });

  test('cancelling while HID.open is pending closes late success', () async {
    final token = HidOpenCancelToken();
    final pending = Completer<JSAny?>();
    final started = Completer<void>();
    acquire = () {
      started.complete();
      return pending.future.toJS;
    };
    final result = expectLater(
        ALLBlueHidDevice.open(selected, retry: retry, cancelToken: token),
        throwsA(isA<ALLBlueHidCancelledException>()));
    await started.future;
    token.cancel();
    await result;
    await expectLater(ALLBlueHidDevice.open(selected, retry: retry),
        throwsA(isA<ALLBlueHidBusyException>()));
    pending.complete(null);
    await Future<void>.delayed(Duration.zero);
    expect(opens, 1);
    expect(closes, 1);
  });
}
