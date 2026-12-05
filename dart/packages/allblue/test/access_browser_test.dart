@TestOn('browser')
library;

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
extension type _Error._(JSObject _) implements JSObject {
  external factory _Error(String message, String name);
}
@JS('Promise.reject')
external JSPromise<JSObject> _reject(JSObject error);

void main() {
  test('Local Network selector is unsupported in browsers', () async {
    const request = AccessRequest.localNetwork();
    expect((await ALLBlue.accessStatus(request)).status, AccessStatus.unsupported);
    expect((await ALLBlue.requestAccess(request)).status, AccessStatus.unsupported);
  });

  late JSObject usb;
  setUp(() {
    final prior = _descriptor(_navigator, 'usb');
    usb = JSObject();
    _define(_navigator, 'usb',
        {'configurable': true, 'value': usb}.jsify() as JSObject);
    ALLBlueWeb.configure(wasmSource: '/never-initialize-for-access');
    addTearDown(() {
      if (prior == null) {
        _navigator.delete('usb'.toJS);
      } else {
        _define(_navigator, 'usb', prior);
      }
      ALLBlueWeb.configure();
    });
  });
  const template = UsbEndpoint(
      vid: 1,
      pid: 2,
      configurationValue: 3,
      interfaceNumber: 4,
      ringCapacity: 900);
  test('silent query, same-model twins, exact grant, then revocation',
      () async {
    JSObject device() => {'vendorId': 1, 'productId': 2}.jsify() as JSObject;
    final a = device(), b = device();
    var devices = [a, b];
    var calls = 0;
    usb['getDevices'] = (() => Future.value(devices.toJS).toJS).toJS;
    usb['requestDevice'] = ((JSObject options) {
      calls++;
      return Future.value(b).toJS;
    }).toJS;
    expect((await ALLBlue.accessStatus(AccessRequest.select(template))).status,
        AccessStatus.selectionNeeded);
    expect((await ALLBlue.accessStatus(AccessRequest.open(template))).status,
        AccessStatus.selectionNeeded);
    expect(calls, 0);
    final grant = await ALLBlue.requestAccess(AccessRequest.select(template));
    expect(grant.status, AccessStatus.ready);
    final target = grant.endpoint! as UsbEndpoint;
    expect(target.configurationValue, 3);
    expect(target.interfaceNumber, 4);
    expect(target.ringCapacity, 900);
    devices = [b, a];
    expect((await ALLBlue.accessStatus(AccessRequest.open(target))).status,
        AccessStatus.ready);
    devices = [a];
    expect((await ALLBlue.accessStatus(AccessRequest.open(target))).status,
        AccessStatus.unavailable);
    await expectLater(ALLBlue.open(target, interactive: true),
        throwsA(isA<ALLBlueNotFoundException>()));
    expect(calls, 1);
  });

  for (final (name, state) in [
    ('NotFoundError', AccessStatus.cancelled),
    ('AbortError', AccessStatus.cancelled),
    ('SecurityError', AccessStatus.denied),
    ('NotAllowedError', AccessStatus.denied),
    ('TimeoutError', AccessStatus.timeout),
  ]) {
    test('chooser maps $name', () async {
      usb['requestDevice'] =
          ((JSObject _) => _reject(_Error('chooser', name))).toJS;
      final access =
          await ALLBlue.requestAccess(AccessRequest.select(template));
      expect(access.status, state);
      expect(access.endpoint, isNull);
    });
  }

  test(
      'separates unavailable chooser, missing observation, and Classic capability',
      () async {
    expect((await ALLBlue.accessStatus(AccessRequest.open(template))).status,
        AccessStatus.unknown);
    expect((await ALLBlue.requestAccess(AccessRequest.select(template))).status,
        AccessStatus.unsupported);
    expect(
        (await ALLBlue.accessStatus(
                AccessRequest.pair(const ClassicEndpoint(deviceId: 'target'))))
            .status,
        AccessStatus.unsupported);
  });
}
