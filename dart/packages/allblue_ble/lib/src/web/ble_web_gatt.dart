part of 'ble_web_interop.dart';

typedef _Char = _JsBluetoothRemoteGattCharacteristic;
typedef _Selection = (_JsBluetoothRemoteGattService, _Char, _Char?, _Char?);

extension type _Properties(JSObject _) implements JSObject {
  external bool get write;
  external bool get writeWithoutResponse;
  external bool get notify;
  external bool get indicate;
  external bool get read;
}

String _canonical(String uuid) {
  final id = uuid.toLowerCase();
  if (RegExp(r'^(?:[0-9a-f]{4}|[0-9a-f]{8})$').hasMatch(id)) {
    return '${id.padLeft(8, '0')}-0000-1000-8000-00805f9b34fb';
  }
  if (!RegExp(r'^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$').hasMatch(id)) {
    throw ALLBlueInvalidArgException('Invalid Bluetooth UUID: $uuid');
  }
  return id;
}

bool _matches(BleUuidMatch selector, String uuid) {
  final id = _canonical(uuid);
  final value = selector.value.toLowerCase();
  if (selector.kind == BleUuidMatchKind.exact) return id == _canonical(value);
  final pattern = selector.kind == BleUuidMatchKind.pattern;
  if (value.length > 72 ||
      !(pattern ? RegExp(r'^[0-9a-f*?-]+$') : RegExp(r'^[0-9a-f-]+$'))
          .hasMatch(value)) {
    throw ALLBlueInvalidArgException('Invalid Bluetooth UUID selector: $value');
  }
  if (!pattern) return id.startsWith(value);
  // Dynamic programming keeps even repeated wildcards bounded by UUID length.
  final row = List.filled(id.length + 1, false)..[0] = true;
  for (final c in value.split('')) {
    var previous = row[0];
    row[0] = previous && c == '*';
    for (var i = 0; i < id.length; i++) {
      final old = row[i + 1];
      row[i + 1] =
          c == '*' ? row[i] || old : previous && (c == '?' || c == id[i]);
      previous = old;
    }
  }
  return row.last;
}

bool? _writeProperty(_Char c, bool? requested) {
  if (requested != true && c.properties.writeWithoutResponse) return false;
  if (requested != false && c.properties.write) return true;
  return null;
}

Future<_Selection> _pickCandidate(
    _JsBluetoothRemoteGattServer server, BleEndpoint endpoint) async {
  final services = (await server.getPrimaryServices().toALLBlueFuture).toDart;
  for (final candidate in endpoint.profileCandidates) {
    _Selection? result;
    for (final s
        in services.where((s) => _matches(candidate.service, s.uuid))) {
      final chars = (await s.getCharacteristics().toALLBlueFuture).toDart;
      Iterable<_Char?> notifications(BleUuidMatch? match) => match == null
          ? [null]
          : chars.where((c) =>
              (c.properties.notify || c.properties.indicate) &&
              _matches(match, c.uuid));
      for (final w in chars.where((c) =>
          _matches(candidate.write, c.uuid) &&
          _writeProperty(c, endpoint.writeWithResponse) != null)) {
        for (final n in notifications(candidate.notify)) {
          for (final f in notifications(candidate.flow)) {
            if (n != null && n.uuid == f?.uuid) continue;
            if (result != null) {
              throw const ALLBlueInvalidArgException(
                  'Ambiguous BLE profile candidate');
            }
            result = (s, w, n, f);
          }
        }
      }
    }
    if (result != null) return result;
  }
  throw const ALLBlueNotFoundException('No matching BLE profile candidate');
}

Future<Uint8List> _readGatt(
    _JsBluetoothRemoteGattServer server, String uuid, String? service) async {
  final wanted = _canonical(uuid);
  final services = (await server.getPrimaryServices().toALLBlueFuture).toDart;
  final serviceId = service == null ? null : _canonical(service);
  _Char? found;
  for (final s
      in services.where((s) => serviceId == null || s.uuid == serviceId)) {
    final chars = (await s.getCharacteristics().toALLBlueFuture).toDart;
    for (final c in chars.where((c) => wanted == c.uuid)) {
      if (found != null) {
        throw const ALLBlueInvalidArgException('Ambiguous GATT read');
      }
      found = c;
    }
  }
  if (found == null) {
    throw const ALLBlueNotFoundException('GATT characteristic not found');
  }
  if (!found.properties.read) {
    throw const ALLBlueUnsupportedException('Characteristic is not readable');
  }
  return _viewBytes(await found.readValue().toALLBlueFuture);
}
