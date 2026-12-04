import 'package:meta/meta.dart';

import 'custom_driver.dart';
import 'net.dart';
import 'options.dart';
import 'transport.dart';
import 'write_mode.dart';

/// Base sealed hierarchy describing a target endpoint for [ALLBlue.open].
@immutable
sealed class ALLBlueEndpoint {
  const ALLBlueEndpoint({this.ringCapacity = 0});

  /// Transport family handled by this endpoint.
  Transport get transport;

  /// Optional inbound ring-buffer capacity in bytes (`0` uses core default).
  final int ringCapacity;
}

/// Adopts a managed connection. Ownership is accepted immediately before attach.
final class CustomEndpoint extends ALLBlueEndpoint {
  const CustomEndpoint(
      {required this.driver,
      this.ownership = DriverOwnership.borrowed,
      this.writeMode = WriteMode.defaultMode,
      super.ringCapacity});
  final CustomDriver driver;
  final DriverOwnership ownership;
  final WriteMode writeMode;
  @override
  Transport get transport => driver.transport;
}

/// Endpoint descriptor for a Bluetooth Low Energy (GATT) peripheral.
@immutable
final class BleEndpoint extends ALLBlueEndpoint {
  const BleEndpoint({
    required this.deviceId,
    this.profile = BleProfile.auto,
    this.preferredMtu,
    this.writeStallTimeout,
    this.ivtFallbackOnCreditTimeout = false,
    this.profileCandidates = const [],
    this.interChunkDelay = Duration.zero,
    this.serviceSelectionOrder = BleServiceSelectionOrder.auto,
    this.serviceUuid,
    this.writeUuid,
    this.notifyUuid,
    this.flowUuid,
    this.writeWithResponse,
    this.writeMode = WriteMode.defaultMode,
    this.overrideChunkSize = 0,
    this.customFlow,
    this.connectTimeout = const Duration(seconds: 10),
    super.ringCapacity = 0,
  });

  /// Platform BLE address or peripheral UUID.
  final String deviceId;

  /// Preset or custom GATT profile.
  final BleProfile profile;
  final int? preferredMtu;
  final Duration? writeStallTimeout;
  final bool ivtFallbackOnCreditTimeout;
  final List<BleProfileCandidate> profileCandidates;
  final Duration interChunkDelay;

  void validateBleOptions() {
    final mtu = preferredMtu;
    if (mtu != null) {
      RangeError.checkValueInInterval(mtu, 23, 517, 'preferredMtu');
    }
    final stall = writeStallTimeout;
    if (stall != null) {
      RangeError.checkValueInInterval(
          stall.inMilliseconds, 1, 0xffffffff, 'writeStallTimeout');
    }
    if (interChunkDelay.isNegative) {
      throw ArgumentError.value(interChunkDelay, 'interChunkDelay');
    }
    RangeError.checkValueInInterval(
        interChunkDelay.inMilliseconds, 0, 0xffffffff, 'interChunkDelay');
    for (final candidate in profileCandidates) {
      for (final selector in [
        candidate.service,
        candidate.write,
        candidate.notify,
        candidate.flow
      ]) {
        if (selector != null &&
            (selector.value.isEmpty || selector.value.contains('\u0000'))) {
          throw ArgumentError.value(selector.value, 'UUID selector');
        }
      }
    }
  }

  final BleServiceSelectionOrder serviceSelectionOrder;

  /// Custom GATT service UUID (required when [profile] is [BleProfile.custom]).
  final String? serviceUuid;

  /// Custom GATT write characteristic UUID.
  final String? writeUuid;

  /// Optional GATT notify/indicate characteristic UUID.
  final String? notifyUuid;

  /// Optional GATT flow-control characteristic UUID.
  final String? flowUuid;

  /// Write property preference: `null` = Auto (`-1`), `false` = WithoutResponse (`0`), `true` = WithResponse (`1`).
  final bool? writeWithResponse;

  /// Default write mode for this channel.
  final WriteMode writeMode;

  /// Optional chunk cap in bytes (`0` uses negotiated MTU).
  final int overrideChunkSize;

  /// Custom flow parser configuration when [writeMode] is [WriteMode.customFlow].
  final CustomFlowConfig? customFlow;

  /// Connection establishment timeout.
  final Duration connectTimeout;

  @override
  Transport get transport => Transport.ble;
}

enum BleUuidMatchKind { exact, prefix, pattern }

final class BleUuidMatch {
  const BleUuidMatch.exact(this.value) : kind = BleUuidMatchKind.exact;
  const BleUuidMatch.prefix(this.value) : kind = BleUuidMatchKind.prefix;
  const BleUuidMatch.pattern(this.value) : kind = BleUuidMatchKind.pattern;
  final BleUuidMatchKind kind;
  final String value;
}

final class BleProfileCandidate {
  const BleProfileCandidate(
      {required this.service, required this.write, this.notify, this.flow});
  final BleUuidMatch service, write;
  final BleUuidMatch? notify, flow;
}

/// Endpoint descriptor for Bluetooth Classic (RFCOMM SPP / Apple MFi).
@immutable
final class ClassicEndpoint extends ALLBlueEndpoint {
  const ClassicEndpoint({
    required this.deviceId,
    this.sppUuid,
    this.rfcommChannel,
    this.mfiProtocol,
    this.secure = true,
    this.overflowPolicy = OverflowPolicy.defaultPolicy,
    this.connectTimeout = const Duration(seconds: 10),
    int ringCapacity = 0,
    int? readBufferCapacity,
  }) : super(ringCapacity: readBufferCapacity ?? ringCapacity);

  int get readBufferCapacity => ringCapacity;

  /// Bluetooth MAC address or Apple ExternalAccessory identifier.
  final String deviceId;

  /// Optional RFCOMM SPP service UUID (defaults to standard SPP `0x1101`).
  final String? sppUuid;

  /// Direct RFCOMM server channel (1–30). Omit to use service discovery.
  final int? rfcommChannel;

  /// Optional Apple ExternalAccessory MFi protocol string.
  final String? mfiProtocol;

  /// Whether to request an authenticated/encrypted RFCOMM socket.
  final bool secure;
  final OverflowPolicy overflowPolicy;

  /// Connection establishment timeout.
  final Duration connectTimeout;

  @override
  Transport get transport => Transport.classic;
}

/// Endpoint descriptor for a direct USB device.
@immutable
final class UsbEndpoint extends ALLBlueEndpoint {
  const UsbEndpoint({
    required this.vid,
    required this.pid,
    this.serialNumber,
    this.deviceId,
    this.configurationValue,
    this.alternateSetting,
    this.detachKernelDriver,
    this.interfaceNumber,
    this.inEndpoint,
    this.outEndpoint,
    this.backend = UsbBackend.auto,
    this.zeroLengthInPolicy = ZeroLengthInPolicy.ignore,
    this.androidFd,
    this.openTimeout = const Duration(seconds: 5),
    super.ringCapacity = 0,
  });

  /// USB Vendor ID.
  final int vid;

  /// USB Product ID.
  final int pid;

  /// Optional USB serial string filter.
  final String? serialNumber;

  /// Exact physical device identifier from discovery.
  final String? deviceId;
  final int? configurationValue;
  final int? alternateSetting;
  final bool? detachKernelDriver;

  /// Optional interface number (`null` maps to `-1` auto-select).
  final int? interfaceNumber;

  /// Optional bulk IN endpoint address (`null` maps to `-1` auto-select).
  final int? inEndpoint;

  /// Optional bulk OUT endpoint address (`null` maps to `-1` auto-select).
  final int? outEndpoint;

  /// USB transport driver backend.
  final UsbBackend backend;
  final ZeroLengthInPolicy zeroLengthInPolicy;

  /// Detached Android `UsbDeviceConnection` file descriptor (`null` maps to `-1`).
  final int? androidFd;

  /// Device open timeout.
  final Duration openTimeout;

  @override
  Transport get transport => Transport.usb;
}

/// Endpoint descriptor for a Serial / UART port.
@immutable
final class SerialEndpoint extends ALLBlueEndpoint {
  const SerialEndpoint({
    required this.path,
    this.baudRate = 115200,
    this.dataBits = 8,
    this.parity = SerialParity.none,
    this.stopBits = SerialStopBits.one,
    this.flowControl = SerialFlowControl.none,
    this.androidFd,
    this.vid,
    this.pid,
    super.ringCapacity = 0,
  });

  /// OS serial port path (e.g. `/dev/ttyUSB0`, `/dev/cu.usbserial-*`, `COM3`).
  final String path;

  /// UART baud rate in bits per second.
  final int baudRate;

  /// Data bits per frame (`5`, `6`, `7`, or `8`).
  final int dataBits;

  /// Parity mode.
  final SerialParity parity;

  /// Stop bits configuration.
  final SerialStopBits stopBits;

  /// Hardware/software serial flow control.
  final SerialFlowControl flowControl;

  /// Optional Android USB-serial detached file descriptor (`null` maps to `-1`).
  final int? androidFd;

  /// Optional USB bridge vendor ID (Android USB-serial).
  final int? vid;

  /// Optional USB bridge product ID (Android USB-serial).
  final int? pid;

  @override
  Transport get transport => Transport.serial;
}

sealed class NetEndpoint extends ALLBlueEndpoint {
  const NetEndpoint({this.bind, this.wifi});
  final WifiHotspotConfig? wifi;
  final NetworkBinding? bind;
  @override
  Transport get transport => Transport.net;
}

final class TcpEndpoint extends NetEndpoint {
  const TcpEndpoint(
      {required this.host,
      required this.port,
      super.bind,
      super.wifi,
      this.connectTimeout = const Duration(seconds: 5),
      this.nodelay = true,
      this.readBufferCapacity = 0,
      this.overflowPolicy = OverflowPolicy.defaultPolicy,
      this.keepalive = const TcpKeepalive(),
      this.recvBufferSize,
      this.sendBufferSize});
  final String host;
  final int port;
  final Duration connectTimeout;
  final bool nodelay;
  final int readBufferCapacity;
  final OverflowPolicy overflowPolicy;
  final TcpKeepalive? keepalive;
  final int? recvBufferSize;
  final int? sendBufferSize;
}

final class UdpEndpoint extends NetEndpoint {
  const UdpEndpoint(
      {this.remoteHost = '',
      this.remotePort = 0,
      super.bind,
      super.wifi,
      this.localPort,
      this.broadcast = false,
      this.multicastGroup,
      this.maxDatagramSize = 1472});
  final String remoteHost;
  final int remotePort;
  final int? localPort;
  final bool broadcast;
  final String? multicastGroup;
  final int maxDatagramSize;
}
