import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../device.dart';
import 'bindings.dart';
import 'library_loader.dart';

final class BleMetadataNative extends Struct {
  external Pointer<Utf8> localName;
  @Uint8()
  external int hasPower;
  @Int16()
  external int power;
  @Size()
  external int serviceCount;
}

final class BleAdvertisementNative extends Struct {
  external BleMetadataNative metadata;
  external Pointer<Utf8> address;
  @Size()
  external int manufacturerCount;
}

final class BleManufacturerNative extends Struct {
  @Uint16()
  external int company;
  external Pointer<Uint8> data;
  @Size()
  external int length;
}

final class BleServiceDataNative extends Struct {
  external Pointer<Utf8> uuid;
  @Size()
  external int uuidLength;
  external Pointer<Uint8> data;
  @Size()
  external int length;
}

typedef _Device = Pointer<AllblueDeviceNative>;

Uint8List _copy(Pointer<Uint8> data, int length) =>
    (length == 0 ? Uint8List(0) : Uint8List.fromList(data.asTypedList(length)))
        .asUnmodifiableView();

BleDetail readBleAdvertisement(
    Pointer<AllblueDeviceNative> device, List<String> uuids) {
  final lib = AllblueNativeLibrary.instance;
  final symbols = lib.library;
  return using((arena) {
    final ad = arena<BleAdvertisementNative>();
    final manufacturer = <(int, Uint8List)>[];
    final services = <(String, Uint8List)>[];
    if (symbols.providesSymbol('allblue_device_ble_advertisement')) {
      final query = symbols.lookupFunction<
              Int32 Function(_Device, Pointer<BleAdvertisementNative>),
              int Function(_Device, Pointer<BleAdvertisementNative>)>(
          'allblue_device_ble_advertisement');
      lib.checkStatus(query(device, ad));
      final record = arena<BleManufacturerNative>();
      final get = symbols.lookupFunction<
              Int32 Function(_Device, Size, Pointer<BleManufacturerNative>),
              int Function(_Device, int, Pointer<BleManufacturerNative>)>(
          'allblue_device_ble_manufacturer_record');
      for (var i = 0; i < ad.ref.manufacturerCount; i++) {
        lib.checkStatus(get(device, i, record));
        manufacturer.add(
            (record.ref.company, _copy(record.ref.data, record.ref.length)));
      }
    } else {
      final legacy = device.ref;
      if (legacy.manufacturerData != nullptr) {
        manufacturer.add((
          legacy.manufacturerCompanyId,
          _copy(legacy.manufacturerData, legacy.manufacturerDataLen)
        ));
      }
      if (symbols.providesSymbol('allblue_device_ble_metadata')) {
        final query = symbols.lookupFunction<
            Int32 Function(_Device, Pointer<BleMetadataNative>),
            int Function(_Device,
                Pointer<BleMetadataNative>)>('allblue_device_ble_metadata');
        lib.checkStatus(query(device, ad.cast<BleMetadataNative>()));
      }
    }
    final metadata = ad.ref.metadata;
    if (metadata.serviceCount > 0) {
      final record = arena<BleServiceDataNative>();
      final get = symbols.lookupFunction<
              Int32 Function(_Device, Size, Pointer<BleServiceDataNative>),
              int Function(_Device, int, Pointer<BleServiceDataNative>)>(
          'allblue_device_ble_service_data');
      for (var i = 0; i < metadata.serviceCount; i++) {
        lib.checkStatus(get(device, i, record));
        services.add((
          record.ref.uuid.toDartString(length: record.ref.uuidLength),
          _copy(record.ref.data, record.ref.length)
        ));
      }
    }
    return BleDetail(
      rssi: device.ref.rssi,
      connectable: device.ref.connectable != 0,
      serviceUuids: uuids,
      manufacturerData: List.unmodifiable(manufacturer),
      serviceData: List.unmodifiable(services),
      address: ad.ref.address == nullptr ? null : ad.ref.address.toDartString(),
      localName: metadata.localName == nullptr
          ? null
          : metadata.localName.toDartString(),
      txPowerDbm: metadata.hasPower == 0 ? null : metadata.power,
    );
  });
}
