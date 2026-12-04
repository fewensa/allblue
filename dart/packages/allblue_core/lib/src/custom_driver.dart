import 'dart:async';
import 'dart:typed_data';

import 'ble_channel.dart';
import 'channel.dart';
import 'transport.dart';
import 'write_report.dart';

enum DriverOwnership { borrowed, transferred }

enum DriverFraming { stream, datagram }

/// An attachment-specific receive handle. Callbacks after detachment are ignored.
abstract interface class CustomDriverSink {
  void bytes(Uint8List data);
  void packet(ALLBluePacket packet);
  void disconnect(DisconnectReason reason);
}

/// One outbound packet. Call [submitted] when the host accepts submission,
/// before waiting for its result. [cancelled] signals this write's cutoff.
abstract interface class CustomPacketWrite {
  bool get isCancelled;
  Future<void> get cancelled;
  void submitted();
}

/// A caller-owned connection on the current Dart isolate.
abstract interface class CustomDriver {
  Transport get transport;
  DriverFraming get framing;
  int get maxPacketSize;
  WriteConfirmation get confirmation;
  bool get observesSubmission;

  FutureOr<void> attach(CustomDriverSink sink);
  FutureOr<void> detach(CustomDriverSink sink);
  FutureOr<void> close();

  /// Returns the confirmed prefix, or throws [FrameWriteFailure] on partial failure.
  FutureOr<int> writePacket(Uint8List bytes, CustomPacketWrite operation);
}

/// Implement in addition to [CustomDriver] to expose a typed BLE channel.
abstract interface class CustomGattDriver {
  Future<Uint8List> readCharacteristic(String characteristicUuid,
      {String? serviceUuid, required Duration timeout});
  Future<BleMtu> mtu();
  Stream<BleMtu> watchMtu();
  Future<BleProfileInfo> profileInfo();
}
