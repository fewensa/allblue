@TestOn('browser')
library;

import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

@JS('navigator')
external JSObject get _navigator;
@JS('Object.defineProperty')
external void _define(JSObject obj, String key, JSObject descriptor);
@JS('Object.getOwnPropertyDescriptor')
external JSObject? _descriptor(JSObject obj, String key);

void main() {
  test('passive GATT open never chooses a substitute for a missing ID',
      () async {
    final previous = _descriptor(_navigator, 'bluetooth');
    final bt = JSObject();
    _define(_navigator, 'bluetooth',
        {'configurable': true, 'value': bt}.jsify() as JSObject);
    addTearDown(() {
      if (previous == null) {
        _navigator.delete('bluetooth'.toJS);
      } else {
        _define(_navigator, 'bluetooth', previous);
      }
    });
    final device = {'id': 'selected'}.jsify() as JSObject;
    var requests = 0;
    bt['getDevices'] = (() => Future.value([device].toJS).toJS).toJS;
    bt['requestDevice'] = ((JSObject options) {
      requests++;
      return Future.value(device).toJS;
    }).toJS;
    final host = createBrowserBleWebDriver(BleInMemoryWasmAbi()).host;
    await expectLater(host.connect(const BleEndpoint(deviceId: 'missing')),
        throwsA(isA<ALLBlueNotFoundException>()));
    await expectLater(
        host.connect(const BleEndpoint(deviceId: 'selected')),
        throwsA(isA<ALLBlueUnsupportedException>()
            .having((e) => e.message, 'message', contains('GATT'))));
    expect(requests, 0);
  });
}
