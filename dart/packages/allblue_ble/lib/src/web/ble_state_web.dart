import 'dart:async';
import 'dart:js_interop';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/allblue_web.dart';

@JS('navigator')
external _Navigator get _navigator;

extension type _Navigator(JSObject _) implements JSObject {
  external JSObject? get bluetooth;
  external _Permissions? get permissions;
}
extension type _Permissions(JSObject _) implements JSObject {
  external JSPromise<_Status> query(JSObject descriptor);
}
extension type _Status(JSObject _) implements JSObject {
  external String get state;
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}
Future<_Status?> _permission() async {
  try {
    return await _navigator.permissions
        ?.query({'name': 'bluetooth'}.jsify()! as JSObject)
        .toALLBlueFuture;
  } on Object {
    return null;
  }
}

BleAdapterState _state(_Status? permission) {
  if (permission?.state == 'denied') return BleAdapterState.unauthorized;
  return _navigator.bluetooth == null
      ? BleAdapterState.unsupported
      : BleAdapterState.unknown;
}

Future<BleAdapterState> nativeBleAdapterState() async =>
    _state(await _permission());

Stream<BleAdapterState> nativeBleAdapterChanges() {
  late final StreamController<BleAdapterState> controller;
  _Status? status;
  var cancelled = false;
  BleAdapterState? previous;
  void publish() {
    final current = _state(status);
    if (!cancelled && current != previous) controller.add(current);
    previous = current;
  }

  final listener = ((JSObject _) => publish()).toJS;
  controller = StreamController(onListen: () async {
    status = await _permission();
    if (cancelled) return;
    status?.addEventListener('change', listener);
    publish();
    if (status == null) unawaited(controller.close());
  }, onCancel: () {
    cancelled = true;
    status?.removeEventListener('change', listener);
  });
  return controller.stream;
}
