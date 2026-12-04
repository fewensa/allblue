import 'dart:typed_data';

import 'package:meta/meta.dart';

import 'endpoint.dart';
import 'net.dart';
import 'transport.dart';

/// Transport-specific metadata attached to an [ALLBlueDevice].
@immutable
sealed class DeviceDetail {
  const DeviceDetail();
}

/// Discovery metadata for a Bluetooth Low Energy peripheral.
@immutable
final class BleDetail extends DeviceDetail {
  const BleDetail({
    required this.rssi,
    required this.connectable,
    this.serviceUuids = const [],
    this.manufacturerData = const [],
    this.localName,
    this.address,
    this.txPowerDbm,
    this.serviceData = const [],
  });

  final int rssi;
  final bool connectable;
  final List<String> serviceUuids;
  /// Frames in advertising order, including repeated company IDs.
  final List<(int companyId, Uint8List data)> manufacturerData;
  final String? localName;
  /// Observed address, when supplied separately from the openable device ID.
  final String? address;
  final int? txPowerDbm;
  final List<(String uuid, Uint8List data)> serviceData;
}

/// Discovery metadata for a Bluetooth Classic device.
@immutable
final class ClassicDetail extends DeviceDetail {
  const ClassicDetail({
    required this.paired,
    this.rssi,
    this.sppUuids = const [],
    this.mfiProtocols = const [],
  });

  final bool paired;
  final int? rssi;
  final List<String> sppUuids;
  final List<String> mfiProtocols;
}

@immutable
final class UsbInterfaceDescriptor {
  const UsbInterfaceDescriptor(this.number, this.alternateSetting, this.classCode,
      this.subclassCode, this.protocolCode, this.endpointCount);
  final int number, alternateSetting, classCode, subclassCode, protocolCode, endpointCount;
}

enum UsbHotplugKind { attached, permissionGranted, detached }

@immutable
final class UsbHotplugEvent {
  const UsbHotplugEvent(this.kind, this.device);
  final UsbHotplugKind kind;
  final ALLBlueDevice device;
}

/// Discovery metadata for a USB device.
@immutable
final class UsbDetail extends DeviceDetail {
  const UsbDetail({
    required this.vid,
    required this.pid,
    this.serialNumber,
    this.deviceName,
    this.interfaces = const [],
    this.interfaceNumber,
  });

  final String? deviceName;
  final List<UsbInterfaceDescriptor> interfaces;
  final int vid;
  final int pid;
  final String? serialNumber;
  final int? interfaceNumber;
}

/// Discovery metadata for a Serial / UART port.
@immutable
final class SerialDetail extends DeviceDetail {
  const SerialDetail({
    required this.path,
    this.vid,
    this.pid,
    this.serialNumber,
  });

  final String path;
  final int? vid;
  final int? pid;
  final String? serialNumber;
}

final class NetDetail extends DeviceDetail {
  const NetDetail(
      {required this.protocol,
      required this.host,
      required this.port,
      this.bind,
      this.hostname,
      this.serviceType,
      this.serviceInstanceName,
      this.txtRecords = const [],
      required this.rawProbeResponse});
  final NetProtocol protocol;
  final String host;
  final int port;
  final NetworkBinding? bind;
  final String? hostname;
  final String? serviceType;
  final String? serviceInstanceName;
  final List<(String key, Uint8List value)> txtRecords;
  final Uint8List rawProbeResponse;
}

/// Unified device envelope returned by [ALLBlue.devices] and [ALLBlue.discover].
@immutable
final class ALLBlueDevice {
  const ALLBlueDevice({
    required this.id,
    required this.name,
    required this.transport,
    required this.detail,
  });

  /// Transport-scoped stable identifier.
  final String id;

  /// Optional human-readable advertised or system name.
  final String? name;

  /// Transport family that discovered this device.
  final Transport transport;

  /// Transport-specific metadata payload.
  final DeviceDetail detail;

  /// Constructs a default-configured [ALLBlueEndpoint] matching this device.
  ALLBlueEndpoint toEndpoint() {
    return switch (detail) {
      NetDetail(:final protocol, :final host, :final port, :final bind) =>
        protocol == NetProtocol.tcp
            ? TcpEndpoint(host: host, port: port, bind: bind)
            : UdpEndpoint(remoteHost: host, remotePort: port, bind: bind),
      BleDetail() => BleEndpoint(deviceId: id),
      ClassicDetail(:final sppUuids, :final mfiProtocols) => ClassicEndpoint(
          deviceId: id,
          sppUuid: sppUuids.isNotEmpty ? sppUuids.first : null,
          mfiProtocol: mfiProtocols.isNotEmpty ? mfiProtocols.first : null,
        ),
      UsbDetail(
        :final vid,
        :final pid,
        :final serialNumber,
        :final interfaceNumber
      ) =>
        UsbEndpoint(
          deviceId: id,
          vid: vid,
          pid: pid,
          serialNumber: serialNumber,
          interfaceNumber: interfaceNumber,
        ),
      SerialDetail(:final path, :final vid, :final pid) => SerialEndpoint(
          path: path,
          vid: vid,
          pid: pid,
        ),
    };
  }

  @override
  String toString() =>
      'ALLBlueDevice(id: $id, name: $name, transport: ${transport.name})';
}
