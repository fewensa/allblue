import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

/// Run from a Flutter app or desktop Dart bench with a selected printer ID.
/// Include platform, adapter, firmware and external ATT trace in the bench record.
Future<void> runIvtWorkload({
  required String deviceId,
  required Uint8List payload,
  required void Function(Map<String, Object?> event) record,
  required Duration stallTimeout,
  bool fallback = false,
}) async {
  final clock = Stopwatch()..start();
  void log(String event, Map<String, Object?> fields) => record({
        'event': event,
        'utc': DateTime.now().toUtc().toIso8601String(),
        'elapsedUs': clock.elapsedMicroseconds,
        ...fields,
      });

  final channel = await ALLBlue.open(BleEndpoint(
    deviceId: deviceId,
    profile: BleProfile.ivtFf00,
    writeMode: WriteMode.ivtFf03,
    writeStallTimeout: stallTimeout,
    ivtFallbackOnCreditTimeout: fallback,
  ));
  StreamSubscription<ALLBluePacket>? packets;
  try {
    if (channel is ALLBluePacketChannel) {
      packets = channel.watchPackets().listen((p) {
        if (p.kind == PacketKind.flowControl) {
          log('flow', {
            'characteristic': p.characteristicUuid,
            'bytes': p.data.toList()
          });
        }
      },
          onError: (Object error) =>
              log('packetWatchError', {'error': error.toString()}));
    }
    if (channel is BleChannel) {
      final profile = await channel.profileInfo();
      final limits = await channel.mtu();
      log('opened', {
        'deviceId': deviceId,
        'writeUuid': profile.writeUuid,
        'withResponse': profile.writeWithResponse,
        'attMtu': limits.attMtu,
        'maxWritePayload': limits.maxWritePayload,
        'peerLimit': limits.peerLimit,
        'effectivePayload': limits.effectivePayload,
        'stallMs': stallTimeout.inMilliseconds,
        'fallback': fallback
      });
    }
    log('writeStarted', {'length': payload.length});
    await channel.write(payload, mode: WriteMode.ivtFf03);
    log('writeReturned', {'length': payload.length});
  } catch (error) {
    log('error', {'message': error.toString()});
    rethrow;
  } finally {
    try {
      await packets?.cancel();
    } finally {
      await channel.close();
    }
  }
}
