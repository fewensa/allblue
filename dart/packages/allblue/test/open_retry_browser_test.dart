@TestOn('browser')
library;

import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

@JS('navigator')
external JSObject get _navigator;
@JS('Object.defineProperty')
external void _define(JSObject obj, String key, JSObject descriptor);
@JS('Object.getOwnPropertyDescriptor')
external JSObject? _descriptor(JSObject obj, String key);
@JS('DOMException')
extension type _DomException._(JSObject _) implements JSObject {
  external factory _DomException(String message, String name);
}
@JS('Promise.reject')
external JSPromise<JSAny?> _reject(JSAny reason);

const retry = OpenRetry(
    maxAttempts: 2,
    delay: Duration(milliseconds: 2),
    timeout: Duration(seconds: 2));
late SerialEndpoint target;

void replaceApi(String key, JSObject value) {
  final old = _descriptor(_navigator, key);
  _define(_navigator, key,
      {'configurable': true, 'value': value}.jsify() as JSObject);
  addTearDown(() {
    if (old == null) {
      _navigator.delete(key.toJS);
    } else {
      _define(_navigator, key, old);
    }
    ALLBlueWeb.configure();
  });
}

void main() {
  late JSObject port;
  late int opens, closes;
  late JSPromise<JSAny?> Function() acquire;
  setUp(() async {
    opens = closes = 0;
    port = JSObject();
    port['getInfo'] = (() => JSObject()).toJS;
    port['open'] = ((JSObject opts) {
      opens++;
      return acquire();
    }).toJS;
    port['close'] = (() {
      closes++;
      return Future<JSAny?>.value(null).toJS;
    }).toJS;
    final serial = JSObject();
    serial['getPorts'] = (() => Future.value([port].toJS).toJS).toJS;
    serial['addEventListener'] = ((JSString kind, JSFunction cb) {}).toJS;
    serial['removeEventListener'] = ((JSString kind, JSFunction cb) {}).toJS;
    replaceApi('serial', serial);
    ALLBlueWeb.configure();
    final device = (await ALLBlue.devices(transport: Transport.serial)).single;
    target = SerialEndpoint(path: device.id, baudRate: 9600);
  });

  test('selected serial device retries only its acquisition', () async {
    acquire = () => opens == 1
        ? _reject(_DomException('in use', 'BusyError'))
        : Future<JSAny?>.value(null).toJS;
    final channel = await ALLBlue.open(target, retry: retry);
    expect(opens, 2);
    await channel.close();
    expect(closes, 1);
  });

  test('one-attempt default and terminal errors', () async {
    acquire = () => _reject(_DomException('busy', 'BusyError'));
    await expectLater(
        ALLBlue.open(target), throwsA(isA<ALLBlueBusyException>()));
    for (final (name, type) in [
      ('NetworkError', isA<ALLBlueDisconnectedException>()),
      ('InvalidStateError', isA<ALLBlueBusyException>()),
      ('AbortError', isA<ALLBlueCancelledException>()),
      ('NotAllowedError', isA<ALLBluePermissionException>()),
      ('NotSupportedError', isA<ALLBlueUnsupportedException>()),
      ('NotFoundError', isA<ALLBlueNotFoundException>()),
    ]) {
      opens = 0;
      acquire = () => _reject(_DomException(name, name));
      await expectLater(ALLBlue.open(target, retry: retry), throwsA(type));
      expect(opens, 1);
    }
  });

  test('one deadline includes retry delay and cancellation interrupts a wait',
      () async {
    const slowRetry = OpenRetry(
        maxAttempts: 2,
        delay: Duration(seconds: 5),
        timeout: Duration(milliseconds: 100));
    acquire = () => _reject(_DomException('busy', 'BusyError'));
    await expectLater(ALLBlue.open(target, retry: slowRetry),
        throwsA(isA<ALLBlueTimeoutException>()));
    expect(opens, 1);
    final token = OpenCancelToken();
    final started = Completer<void>();
    acquire = () {
      started.complete();
      return _reject(_DomException('busy', 'BusyError'));
    };
    final result = expectLater(
        ALLBlue.open(target, retry: slowRetry, cancelToken: token),
        throwsA(isA<ALLBlueCancelledException>()));
    await started.future;
    await Future<void>.delayed(Duration.zero);
    token.cancel();
    await result;
    expect(opens, 2);
  });

  test(
      'late open closes the selected port and prevents overlapping acquisition',
      () async {
    final token = OpenCancelToken();
    final ready = Completer<JSAny?>();
    final started = Completer<void>();
    acquire = () {
      started.complete();
      return ready.future.toJS;
    };
    final failure = expectLater(
        ALLBlue.open(target, retry: retry, cancelToken: token),
        throwsA(isA<ALLBlueCancelledException>()));
    await started.future;
    token.cancel();
    await failure;
    await expectLater(ALLBlue.open(target, retry: retry),
        throwsA(isA<ALLBlueBusyException>()));
    expect(opens, 1);
    ready.complete(null);
    await Future<void>.delayed(Duration.zero);
    expect(closes, 1);
  });

  test('invalid retry fails before physical acquisition', () async {
    await expectLater(
        ALLBlue.open(target,
            retry: const OpenRetry(
                maxAttempts: 0,
                delay: Duration.zero,
                timeout: Duration(seconds: 1))),
        throwsA(isA<ALLBlueInvalidArgException>()));
    expect(opens, 0);
  });
  test('two GATT acquisition attempts share the selected device', () async {
    final bluetooth = JSObject();
    final device = JSObject();
    final gatt = JSObject();
    int requests = 0, attempts = 0;
    device['id'] = 'selected'.toJS;
    device['gatt'] = gatt;
    bluetooth['requestDevice'] = ((JSObject options) {
      requests++;
      return Future.value(device).toJS;
    }).toJS;
    gatt['connect'] = (() {
      attempts++;
      return _reject(_DomException(
          'connect', attempts == 1 ? 'TimeoutError' : 'NetworkError'));
    }).toJS;
    replaceApi('bluetooth', bluetooth);
    ALLBlueWeb.configure();
    await expectLater(
        ALLBlue.open(const BleEndpoint(deviceId: ''), interactive: true, retry: retry),
        throwsA(isA<ALLBlueDisconnectedException>()));
    expect(requests, 1);
    expect(attempts, 2);
  });

  test(
      'WebUSB caps attempts by the endpoint timeout and closes a late acquisition',
      () async {
    final usb = JSObject();
    final device = JSObject();
    final started = Completer<void>();
    final ready = Completer<JSAny?>();
    int attempts = 0, released = 0;
    device['vendorId'] = 1.toJS;
    device['productId'] = 2.toJS;
    device['opened'] = false.toJS;
    device['open'] = (() {
      attempts++;
      started.complete();
      return ready.future.toJS;
    }).toJS;
    device['close'] = (() {
      released++;
      return Future<JSAny?>.value(null).toJS;
    }).toJS;
    usb['getDevices'] = (() => Future.value([device].toJS).toJS).toJS;
    replaceApi('usb', usb);
    ALLBlueWeb.configure();
    const endpoint =
        UsbEndpoint(vid: 1, pid: 2, openTimeout: Duration(milliseconds: 35));
    final result = expectLater(ALLBlue.open(endpoint, retry: retry),
        throwsA(isA<ALLBlueTimeoutException>()));
    await started.future;
    await result;
    ready.complete(null);
    await Future<void>.delayed(Duration.zero);
    expect(attempts, 1);
    expect(released, 1);
  });
}
