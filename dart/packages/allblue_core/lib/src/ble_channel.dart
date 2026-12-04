import 'dart:typed_data';

import 'channel.dart';
import 'exception.dart';
import 'write_mode.dart';
import 'write_report.dart';

enum BleAdapterState { unknown, on, off, unauthorized, unsupported }

final class BleMtu {
  const BleMtu(
      {this.attMtu,
      this.maxWritePayload,
      this.peerLimit,
      this.effectivePayload});
  final int? attMtu, maxWritePayload, peerLimit, effectivePayload;
}

final class BleProfileInfo {
  const BleProfileInfo(
      {required this.serviceUuid,
      required this.writeUuid,
      this.notifyUuid,
      this.flowUuid,
      required this.writeWithResponse,
      required this.writeMode});
  final String serviceUuid, writeUuid;
  final String? notifyUuid, flowUuid;
  final bool writeWithResponse;
  final WriteMode writeMode;
}

abstract interface class BleChannel implements ALLBlueChannel {
  Future<Uint8List> readCharacteristic(String characteristicUuid,
      {String? serviceUuid, Duration timeout = const Duration(seconds: 2)});
  Future<BleMtu> mtu();
  Stream<BleMtu> watchMtu();
  Future<BleProfileInfo> profileInfo();
}

extension BleProfileQuery on ALLBlueChannel {
  Future<BleProfileInfo> profileInfo() {
    final channel = this;
    if (channel is BleChannel) return channel.profileInfo();
    throw const ALLBlueUnsupportedException('Channel has no BLE profile');
  }
}

/// Write one characteristic using the same queue and cancellation cutoff as write().
abstract interface class BleCharacteristicReporting
    implements BleCharacteristicChannel {
  Future<WriteReport> writeCharacteristicReport(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode,
      void Function()? onSubmitted});
}

extension BleCharacteristicReports on ALLBlueChannel {
  Future<WriteReport> writeCharacteristicReport(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode,
      void Function()? onSubmitted}) {
    final channel = this;
    if (channel is! BleCharacteristicReporting) {
      throw const ALLBlueUnsupportedException(
          'Targeted BLE write reports unavailable');
    }
    return (channel as BleCharacteristicReporting).writeCharacteristicReport(
        data,
        characteristicUuid: characteristicUuid,
        withResponse: withResponse,
        mode: mode,
        onSubmitted: onSubmitted);
  }
}
