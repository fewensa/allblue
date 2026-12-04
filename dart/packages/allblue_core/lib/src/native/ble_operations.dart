import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';
import '../ble_channel.dart';
import '../write_mode.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'net_open.dart' show nativeText;

Future<Uint8List> readBleCharacteristic(
    int address, String uuid, String? service, Duration timeout) {
  RangeError.checkValueInInterval(
      timeout.inMilliseconds, 0, 0xffffffff, 'timeout');
  if (timeout.isNegative) throw ArgumentError.value(timeout, 'timeout');
  return Isolate.run(() {
    final lib = AllblueNativeLibrary.instance;
    final read = lib.library.lookupFunction<
        Int32 Function(Pointer<AllblueChannel>, Pointer<Utf8>, Pointer<Utf8>,
            Pointer<Uint8>, Size, Uint32, Pointer<Size>),
        int Function(
            Pointer<AllblueChannel>,
            Pointer<Utf8>,
            Pointer<Utf8>,
            Pointer<Uint8>,
            int,
            int,
            Pointer<Size>)>('allblue_ble_read_characteristic');
    return using((arena) {
      const capacity = 512;
      final data = arena<Uint8>(capacity);
      final count = arena<Size>();
      lib.checkStatus(read(
          Pointer.fromAddress(address),
          nativeText(arena, service),
          nativeText(arena, uuid),
          data,
          capacity,
          timeout.inMilliseconds,
          count));
      RangeError.checkValueInInterval(count.value, 0, capacity);
      return Uint8List.fromList(data.asTypedList(count.value));
    });
  });
}

final class _Profile extends Struct {
  @Array(37)
  external Array<Uint8> service;
  @Array(37)
  external Array<Uint8> write;
  @Array(37)
  external Array<Uint8> notify;
  @Array(37)
  external Array<Uint8> flow;
  @Int32()
  external int response;
  @Int32()
  external int mode;
}

BleProfileInfo readBleProfile(Pointer<AllblueChannel> channel) {
  final lib = AllblueNativeLibrary.instance;
  final query = lib.library.lookupFunction<
      Int32 Function(Pointer<AllblueChannel>, Pointer<_Profile>),
      int Function(Pointer<AllblueChannel>,
          Pointer<_Profile>)>('allblue_ble_profile_info');
  String uuid(Array<Uint8> raw) => String.fromCharCodes(
      [for (var i = 0; i < 37 && raw[i] != 0; i++) raw[i]]);
  return using((arena) {
    final out = arena<_Profile>();
    lib.checkStatus(query(channel, out));
    final row = out.ref;
    return BleProfileInfo(
        serviceUuid: uuid(row.service),
        writeUuid: uuid(row.write),
        notifyUuid: row.notify[0] == 0 ? null : uuid(row.notify),
        flowUuid: row.flow[0] == 0 ? null : uuid(row.flow),
        writeWithResponse: row.response != 0,
        writeMode: WriteMode.fromCode(row.mode));
  });
}
