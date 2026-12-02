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
  late JSObject bt;
  JSObject? previous;
  setUp(() {
    previous = _descriptor(_navigator, 'bluetooth');
    bt = JSObject();
    _define(_navigator, 'bluetooth',
        {'configurable': true, 'value': bt}.jsify() as JSObject);
  });
  tearDown(() {
    if (previous == null) {
      _navigator.delete('bluetooth'.toJS);
    } else {
      _define(_navigator, 'bluetooth', previous!);
    }
  });

  test('rejected enumeration falls back to the chooser', () async {
    final device = {'id': 'selected'}.jsify() as JSObject;
    var requests = 0;
    bt['getDevices'] = (() =>
        Future<JSArray<JSObject>>.error(UnsupportedError('Unavailable'))
            .toJS).toJS;
    bt['requestDevice'] = ((JSObject options) {
      requests++;
      return Future.value(device).toJS;
    }).toJS;
    final host = createBrowserBleWebDriver(BleInMemoryWasmAbi()).host;
    await expectLater(
        host.connect(const BleEndpoint(deviceId: 'target')),
        throwsA(isA<ALLBlueUnsupportedException>()
            .having((e) => e.message, 'message', contains('GATT'))));
    expect(requests, 1);
  });

  for (final granted in [true, false]) {
    test('chooser options and granted lookup (getDevices: $granted)', () async {
      final dev = {'id': 'selected'}.jsify() as JSObject;
      if (granted) {
        bt['getDevices'] = (() => Future.value([dev].toJS).toJS).toJS;
      }
      final requests = <Map<Object?, Object?>>[];
      bt['requestDevice'] = ((JSObject options) {
        requests.add(options.dartify()! as Map<Object?, Object?>);
        return Future.value(dev).toJS;
      }).toJS;
      final host = createBrowserBleWebDriver(BleInMemoryWasmAbi()).host;
      // The selected mock deliberately stops at the GATT boundary.
      final noGatt = throwsA(isA<ALLBlueUnsupportedException>()
          .having((e) => e.message, 'message', contains('GATT')));
      await expectLater(
          host.connect(const BleEndpoint(deviceId: 'selected')), noGatt);
      expect(requests.length, granted ? 0 : 1);
      if (!granted) expect(requests.single['acceptAllDevices'], true);
      const custom = '12345678-0000-1000-8000-00805f9b34fb';
      await expectLater(
          host.connect(
              const BleEndpoint(deviceId: 'missing', serviceUuid: custom)),
          noGatt);
      expect(requests.last['filters'], [
        {
          'services': [custom]
        }
      ]);
      expect(
          requests.last['optionalServices'],
          unorderedEquals([
            BleGattProfileUuids.ivtService,
            BleGattProfileUuids.fscService,
            BleGattProfileUuids.nusService,
            custom,
          ]));
    });
  }
}
