import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../device.dart';
import '../transport.dart';
import 'bindings.dart';
import 'usb_interfaces.dart';

/// Marshals a borrowed C `allblue_device_t` struct into an immutable Dart value.
ALLBlueDevice marshalNativeDevice(Pointer<AllblueDeviceNative> ptr) {
  final native = ptr.ref;
  final id = native.id == nullptr ? '' : native.id.toDartString();
  final name = native.name == nullptr ? null : native.name.toDartString();
  final transport = Transport.fromCode(native.transport);
  final uuids = _readStringArray(native.serviceUuids, native.serviceUuidsLen);
  final serialNumber = native.serialNumber == nullptr
      ? null
      : native.serialNumber.toDartString();

  final DeviceDetail detail;
  switch (transport) {
    case Transport.ble:
      final manufacturerData = <(int, Uint8List)>[];
      if (native.manufacturerData != nullptr &&
          native.manufacturerDataLen > 0) {
        final copy = Uint8List.fromList(
          native.manufacturerData.asTypedList(native.manufacturerDataLen),
        );
        manufacturerData.add((native.manufacturerCompanyId, copy));
      }
      detail = BleDetail(
        rssi: native.rssi,
        connectable: native.connectable != 0,
        serviceUuids: uuids,
        manufacturerData: List.unmodifiable(manufacturerData),
      );
    case Transport.classic:
      final sppUuids = <String>[];
      final mfiProtocols = <String>[];
      for (final item in uuids) {
        if (isDeviceUuid(item)) {
          sppUuids.add(item);
        } else {
          mfiProtocols.add(item);
        }
      }
      detail = ClassicDetail(
        paired: native.paired != 0,
        rssi: native.rssi == 0 ? null : native.rssi,
        sppUuids: List.unmodifiable(sppUuids),
        mfiProtocols: List.unmodifiable(mfiProtocols),
      );
    case Transport.usb:
      detail = UsbDetail(
        deviceName: native.path == nullptr ? null : native.path.toDartString(),
        interfaces: native.path == nullptr ? const [] : usbInterfaces(ptr),
        vid: native.vid,
        pid: native.pid,
        serialNumber: serialNumber,
        interfaceNumber:
            native.interfaceNumber < 0 ? null : native.interfaceNumber,
      );
    case Transport.serial:
      final path = native.path == nullptr ? id : native.path.toDartString();
      detail = SerialDetail(
        path: path,
        vid: native.vid == 0 ? null : native.vid,
        pid: native.pid == 0 ? null : native.pid,
        serialNumber: serialNumber,
      );
    case Transport.net:
      throw StateError('Net discovery requires a native net detail');
    case Transport.all:
      throw StateError('Device cannot report Transport.all');
  }

  return ALLBlueDevice(
    id: id,
    name: name,
    transport: transport,
    detail: detail,
  );
}

List<String> _readStringArray(Pointer<Pointer<Utf8>> ptr, int count) {
  if (ptr == nullptr || count <= 0) {
    return const [];
  }
  final out = <String>[];
  for (var i = 0; i < count; i++) {
    final item = ptr[i];
    if (item != nullptr) {
      out.add(item.toDartString());
    }
  }
  return List.unmodifiable(out);
}

final _uuidPattern = RegExp(
  r'^[0-9a-fA-F]{4}$|^[0-9a-fA-F]{8}$|'
  r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
);

bool isDeviceUuid(String value) => _uuidPattern.hasMatch(value);
