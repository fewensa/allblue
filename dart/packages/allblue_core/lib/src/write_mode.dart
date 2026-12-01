import 'dart:typed_data';

import 'package:meta/meta.dart';

/// Unified pluggable write and flow-control mode matching `allblue_write_mode_t`.
enum WriteMode {
  /// Uses the channel's configured default write mode.
  defaultMode(0),

  /// One write call equals one packet with no automatic slicing.
  singlePacket(1),

  /// Automatic dynamic MTU slicing with transport backpressure.
  chunked(2),

  /// Built-in IVT FF03 credit (`0x01`) and LE u16 MTU (`0x02`) protocol.
  ivtFf03(3),

  /// User-defined flow-control protocol via [CustomFlowConfig].
  customFlow(1000);

  const WriteMode(this.code);

  /// Canonical C ABI integer selector.
  final int code;

  /// Converts a raw C ABI integer mode selector into [WriteMode].
  static WriteMode fromCode(int code) {
    return switch (code) {
      0 => WriteMode.defaultMode,
      1 => WriteMode.singlePacket,
      2 => WriteMode.chunked,
      3 => WriteMode.ivtFf03,
      1000 => WriteMode.customFlow,
      _ =>
        throw ArgumentError.value(code, 'code', 'Unknown ALLBlue write mode'),
    };
  }
}

/// Decision returned by a custom flow-control packet parser.
@immutable
final class FlowDecision {
  const FlowDecision({this.creditDelta = 0, this.newMtu});

  /// Delta to apply to the channel's available send credits.
  final int creditDelta;

  /// Optional updated peer MTU in bytes (ignored when `null` or `<= 0`).
  final int? newMtu;

  @override
  bool operator ==(Object other) {
    return other is FlowDecision &&
        other.creditDelta == creditDelta &&
        other.newMtu == newMtu;
  }

  @override
  int get hashCode => Object.hash(creditDelta, newMtu);

  @override
  String toString() =>
      'FlowDecision(creditDelta: $creditDelta, newMtu: $newMtu)';
}

/// Callback invoked for each inbound flow-control packet under [WriteMode.customFlow].
typedef FlowPacketParser = FlowDecision Function(Uint8List packet);

/// Configuration for [WriteMode.customFlow] (`ALLBLUE_WRITE_CUSTOM_FLOW = 1000`).
@immutable
final class CustomFlowConfig {
  const CustomFlowConfig({
    required this.parsePacket,
    this.initialCredits = 0,
    this.initialMtu = 0,
  });

  /// Initial credit count granted before any inbound flow packet arrives.
  final int initialCredits;

  /// Optional initial MTU cap in bytes (`0` defers to negotiated transport MTU).
  final int initialMtu;

  /// Synchronous parser translating an inbound flow packet into a [FlowDecision].
  final FlowPacketParser parsePacket;
}
