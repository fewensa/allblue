part of 'ble_web_interop.dart';

Future<_JsBluetoothDevice> _chooseDevice(
    _JsBluetooth bt, BleEndpoint endpoint) async {
  if (endpoint.deviceId.isNotEmpty && bt.has('getDevices')) {
    try {
      final granted = await bt.getDevices()?.toALLBlueFuture;
      for (final device in granted?.toDart ?? <_JsBluetoothDevice>[]) {
        if (device.id == endpoint.deviceId) return device;
      }
    } on ALLBlueCancelledException {
      rethrow;
    } catch (_) {
      // Some browsers expose the enumeration method but reject its use.
      if (!bt.has('requestDevice')) rethrow;
    }
  }
  if (!bt.has('requestDevice')) {
    throw const ALLBlueUnsupportedException(
        'Web Bluetooth device selection is unavailable');
  }
  final custom = endpoint.serviceUuid;
  final services = {
    BleGattProfileUuids.ivtService,
    BleGattProfileUuids.fscService,
    BleGattProfileUuids.nusService,
    if (custom != null) custom,
    for (final c in endpoint.profileCandidates)
      if (c.service.kind == BleUuidMatchKind.exact) _canonical(c.service.value),
  };
  final options = {
    if (custom == null)
      'acceptAllDevices': true
    else
      'filters': [
        {
          'services': [custom]
        }
      ],
    'optionalServices': services.toList(),
  };
  return bt.requestDevice(options.jsify() as JSObject).toALLBlueFuture;
}
