part of 'ffi_channel.dart';

final class _FfiBleChannel extends FfiALLBlueChannel implements BleChannel {
  _FfiBleChannel(
      {required super.channel, required super.tcp, super.initialCustomFlow})
      : super._();

  @override
  Future<Uint8List> readCharacteristic(String characteristicUuid,
          {String? serviceUuid,
          Duration timeout = const Duration(seconds: 2)}) =>
      _trackOp((ch) => readBleCharacteristic(
          ch.address, characteristicUuid, serviceUuid, timeout));

  @override
  Future<BleMtu> mtu() async {
    final lib = AllblueNativeLibrary.instance;
    return using((arena) {
      final out = arena<NativeBleMtu>();
      final query = lib.library.lookupFunction<
          Int32 Function(Pointer<AllblueChannel>, Pointer<NativeBleMtu>),
          int Function(Pointer<AllblueChannel>,
              Pointer<NativeBleMtu>)>('allblue_ble_mtu');
      lib.checkStatus(query(_requireOpen(), out));
      return out.ref.copy();
    });
  }

  @override
  Stream<BleMtu> watchMtu() => nativeBleMtuChanges(_requireOpen);

  @override
  Future<BleProfileInfo> profileInfo() async => readBleProfile(_requireOpen());
}
