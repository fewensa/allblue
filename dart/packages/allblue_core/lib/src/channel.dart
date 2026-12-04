import 'dart:typed_data';

import 'connection_state.dart';
import 'write_mode.dart';

enum PacketKind { data, flowControl }

/// One incoming packet. BLE notifications can carry canonical source UUIDs.
final class ALLBluePacket {
  const ALLBluePacket(this.data,
      {this.serviceUuid,
      this.characteristicUuid,
      this.kind = PacketKind.data,
      this.remoteIp,
      this.remotePort,
      this.source});

  final Uint8List data;
  final PacketKind kind;
  final String? remoteIp;
  final int? remotePort;
  final String? source;
  final String? serviceUuid;
  final String? characteristicUuid;
}

/// Implemented by channels that receive individual packets from their transport.
abstract interface class ALLBluePacketChannel implements ALLBlueChannel {
  Stream<ALLBluePacket> watchPackets();
}

extension ALLBluePacketWatching on ALLBlueChannel {
  /// Streams complete packets from a packet-capable channel.
  Stream<ALLBluePacket> watchPackets() {
    final channel = this;
    if (channel is ALLBluePacketChannel) return channel.watchPackets();
    return Stream.error(
        UnsupportedError('This channel does not expose packets'));
  }
}

abstract interface class BleCharacteristicChannel {
  Future<void> writeCharacteristic(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode});
}

extension BleCharacteristicWriting on ALLBlueChannel {
  Future<void> writeCharacteristic(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode}) {
    final channel = this;
    if (channel is BleCharacteristicChannel) {
      return (channel as BleCharacteristicChannel).writeCharacteristic(data,
          characteristicUuid: characteristicUuid,
          withResponse: withResponse,
          mode: mode);
    }
    return Future.error(
        UnsupportedError('BLE characteristic writes are unavailable'));
  }
}

/// The first terminal cause observed by a channel.
enum DisconnectKind {
  localClose,
  deviceRemoved,
  bluetoothLinkLost,
  networkLost,
  peerClosed,
  transportError,
  unknown
}

final class DisconnectReason {
  const DisconnectReason(this.kind, {this.status, this.message});

  final DisconnectKind kind;
  final int? status;
  final String? message;
}

/// Optional source of a witnessed terminal cause on a driver or channel.
abstract interface class DisconnectReasonSource {
  DisconnectReason? get disconnectReason;
}

abstract interface class DisconnectReasonChannel
    implements ALLBlueChannel, DisconnectReasonSource {}

extension ChannelDisconnectReason on ALLBlueChannel {
  /// Available when the channel first reports a terminal state.
  DisconnectReason? get disconnectReason {
    final channel = this;
    if (channel is DisconnectReasonChannel) return channel.disconnectReason;
    return state == ConnectionState.disconnected
        ? const DisconnectReason(DisconnectKind.unknown)
        : null;
  }
}

/// Unified 11-member bidirectional byte channel contract.
///
/// Inbound traffic follows Broadcast-Tee semantics:
/// - Track A ([watch]) opens independent wire-tap queues that never steal
///   bytes from Track B.
/// - Track B ([read], [readExact], [tryRead], [clearReadBuffer]) operates on
///   the dedicated command/response ring buffer.
abstract interface class ALLBlueChannel {
  /// Current connection lifecycle state.
  ConnectionState get state;

  /// Maximum single-packet write payload size in bytes.
  int get maxPacketSize;

  /// Writes [data] using [mode] (defaults to the channel's configured mode).
  Future<void> write(Uint8List data, {WriteMode mode = WriteMode.defaultMode});

  /// Reads up to [maxBytes] from Track B, waiting up to [timeout].
  Future<Uint8List> read({
    int maxBytes = 4096,
    Duration timeout = const Duration(seconds: 2),
  });

  /// Reads exactly [length] bytes from Track B, waiting up to [timeout].
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  });

  /// Non-blocking read of up to [maxBytes] currently buffered in Track B.
  Future<Uint8List> tryRead({int maxBytes = 4096});

  /// Discards buffered Track B bytes without affecting Track A watchers.
  Future<void> clearReadBuffer();

  /// Opens an independent Track A Broadcast-Tee byte stream.
  Stream<Uint8List> watch({int queueCapacity = 65536});

  /// Streams [ConnectionState] lifecycle transitions.
  Stream<ConnectionState> watchState();

  /// Installs a [WriteMode.customFlow] parser, or uninstalls it when [config] is null.
  Future<void> setCustomFlow(CustomFlowConfig? config);

  /// Closes the channel and releases all underlying native resources.
  Future<void> close();
}
