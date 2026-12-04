part of 'ffi_channel.dart';

final class _FfiBleChannel extends FfiALLBlueChannel
    implements BleChannel, BleCharacteristicReporting {
  _FfiBleChannel(
      {required super.channel, required super.tcp, super.initialCustomFlow})
      : super._();

  @override
  Future<WriteReport> writeCharacteristicReport(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode,
      void Function()? onSubmitted}) {
    if (characteristicUuid?.contains('\u0000') ?? false) {
      throw ArgumentError('Embedded null in characteristic UUID');
    }
    if (_closed || _closing) {
      return writeReport(data, mode: mode, onSubmitted: onSubmitted);
    }
    if (!AllblueNativeLibrary.instance.library
        .providesSymbol('allblue_ble_prepared_write_report')) {
      throw const ALLBlueUnsupportedException(
          'Loaded native library lacks targeted write reports');
    }
    return _trackOp((ch) => reportNativeWrite(ch, data, mode.code, onSubmitted,
            (_writeWorker ??= ChannelIoWorker()).writeReport,
            target: [
              characteristicUuid,
              withResponse == null
                  ? -1
                  : withResponse
                      ? 1
                      : 0
            ]));
  }

  @override
  Future<void> writeCharacteristic(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode}) {
    if (!AllblueNativeLibrary.instance.library
        .providesSymbol('allblue_ble_prepared_write_report')) {
      return super.writeCharacteristic(data,
          characteristicUuid: characteristicUuid,
          withResponse: withResponse,
          mode: mode);
    }
    return writeCharacteristicReport(data,
            characteristicUuid: characteristicUuid,
            withResponse: withResponse,
            mode: mode)
        .then((r) => r.throwIfFailed());
  }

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
