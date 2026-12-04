@TestOn('browser')
library;

import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:test/test.dart';

@JS('navigator')
external JSObject get _navigator;
@JS('Object.defineProperty')
external void _define(JSObject obj, String key, JSObject descriptor);
@JS('Object.getOwnPropertyDescriptor')
external JSObject? _descriptor(JSObject obj, String key);

void replaceHid(JSObject? host) {
  final original = _descriptor(_navigator, 'hid');
  _define(_navigator, 'hid',
      {'configurable': true, 'value': host}.jsify() as JSObject);
  addTearDown(() {
    if (original == null) {
      _navigator.delete('hid'.toJS);
    } else {
      _define(_navigator, 'hid', original);
    }
  });
}

void main() {
  test('WebHID state follows actual shared connect listener', () async {
    int starts = 0, stops = 0;
    final hid = JSObject();
    hid['addEventListener'] = ((JSString type, JSFunction callback) {
      starts++;
    }).toJS;
    hid['removeEventListener'] = ((JSString type, JSFunction callback) {
      stops++;
    }).toJS;
    hid['getDevices'] = (() => Future.value(<JSObject>[].toJS).toJS).toJS;
    replaceHid(hid);
    final state = StreamIterator(ALLBlueHidDevice.watchDiscoveryState());
    addTearDown(state.cancel);
    expect(await state.moveNext(), isTrue);
    expect(state.current, isFalse);
    await ALLBlueHidDevice.devices();
    expect(starts, 0);
    final first = ALLBlueHidDevice.discover().listen((_) {});
    addTearDown(first.cancel);
    final second = ALLBlueHidDevice.discover().listen((_) {});
    addTearDown(second.cancel);
    expect(await state.moveNext(), isTrue);
    expect(state.current, isTrue);
    await first.cancel();
    expect(starts, 1);
    expect(stops, 0);
    expect(await ALLBlueHidDevice.isDiscovering(), isTrue);
    await second.cancel();
    expect(await ALLBlueHidDevice.isDiscovering(), isFalse);
    expect(await state.moveNext(), isTrue);
    expect(state.current, isFalse);
    expect(stops, 1);
  });

  test('absent navigator.hid reports unsupported on snapshot and watch',
      () async {
    replaceHid(null);
    await expectLater(ALLBlueHidDevice.isDiscovering(),
        throwsA(isA<ALLBlueHidUnsupportedException>()));
    await expectLater(ALLBlueHidDevice.watchDiscoveryState(),
        emitsError(isA<ALLBlueHidUnsupportedException>()));
  });
}
