part of 'ble_web_interop.dart';

@JS('AbortController')
extension type _Abort._(JSObject _) implements JSObject {
  external factory _Abort();
  external JSObject get signal;
  external void abort();
}
extension type _AdEvent(JSObject _) implements JSObject {
  external String? get name;
  external int? get txPower;
  external int? get rssi;
  external JSArray<JSString>? get uuids;
  external _AdMap? get manufacturerData;
  external _AdMap? get serviceData;
}
extension type _AdMap(JSObject _) implements JSObject {
  external void forEach(JSFunction callback);
}

Stream<ALLBlueDevice> _advertisementStream(
    _JsBluetooth bt, Map<String, ALLBlueDevice> cache, {void Function() Function()? begin}) {
  late final StreamController<ALLBlueDevice> controller;
  final abort = _Abort();
  final listeners = <(_JsBluetoothDevice, JSFunction)>[];
  var cancelled = false;
  void Function()? end;

  void stop() {
    if (cancelled) return;
    cancelled = true;
    abort.abort();
    end?.call();
    for (final (device, listener) in listeners) {
      device.removeEventListener('advertisementreceived', listener);
    }
  }

  void fail(Object error, StackTrace stack) {
    if (cancelled) return;
    stop();
    controller.addError(error, stack);
    unawaited(controller.close());
  }

  Future<void> start() async {
    try {
      final devices =
          bt.has('getDevices') ? await bt.getDevices()?.toALLBlueFuture : null;
      if (cancelled) return;
      for (final device in devices?.toDart ?? <_JsBluetoothDevice>[]) {
        if (device.id.contains('\x00')) continue;
        controller.add(cache[device.id] ??
            ALLBlueDevice(
                id: device.id,
                name: browserDeviceText(device.name),
                transport: Transport.ble,
                detail: const BleDetail(rssi: 0, connectable: true)));
        if (!device.has('watchAdvertisements')) continue;
        void update(_AdEvent event) {
          if (cancelled) return;
          final records = <(int, Uint8List)>[];
          event.manufacturerData?.forEach(((JSDataView value, JSNumber key) {
            records
                .add((key.toDartInt, _viewBytes(value).asUnmodifiableView()));
          }).toJS);
          final services = <(String, Uint8List)>[];
          event.serviceData?.forEach(((JSDataView value, JSString key) {
            services.add((key.toDart, _viewBytes(value).asUnmodifiableView()));
          }).toJS);
          final uuids = event.uuids?.toDart.map((v) => v.toDart).toList() ?? <String>[];
          if (uuids.any((uuid) => uuid.contains('\x00')) ||
              services.any((record) => record.$1.contains('\x00'))) {
            return;
          }
          final localName = browserDeviceText(event.name);
          final observed = ALLBlueDevice(
              id: device.id,
              name: browserDeviceText(device.name) ?? localName,
              transport: Transport.ble,
              detail: BleDetail(
                  rssi: event.rssi ?? 0,
                  connectable: true,
                  localName: localName,
                  txPowerDbm: event.txPower,
                  serviceUuids: List.unmodifiable(uuids),
                  manufacturerData: List.unmodifiable(records),
                  serviceData: List.unmodifiable(services)));
          cache[device.id] = observed;
          controller.add(observed);
        }

        final listener = update.toJS;
        listeners.add((device, listener));
        device.addEventListener('advertisementreceived', listener);
        final options = JSObject()..['signal'] = abort.signal;
        unawaited(device
            .watchAdvertisements(options)
            .toALLBlueFuture
            .then<void>((_) {
          if (!cancelled) end ??= begin?.call();
        }, onError: fail));
      }
      if (listeners.isEmpty) unawaited(controller.close());
    } catch (e, st) {
      fail(e, st);
    }
  }

  controller = StreamController(onListen: start, onCancel: stop);
  return controller.stream;
}
