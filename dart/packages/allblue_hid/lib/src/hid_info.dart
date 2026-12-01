import 'dart:typed_data';

import 'package:meta/meta.dart';

import 'hid_exception.dart';

/// Physical HID transport bus type matching `ALLBLUE_HID_BUS_*`.
enum HidBusType {
  unknown(0),
  usb(1),
  bluetooth(2),
  bleHogp(3);

  const HidBusType(this.code);

  /// Canonical C ABI integer value.
  final int code;

  /// Converts a raw C ABI bus integer into [HidBusType].
  static HidBusType fromCode(int code) {
    return switch (code) {
      1 => HidBusType.usb,
      2 => HidBusType.bluetooth,
      3 => HidBusType.bleHogp,
      _ => HidBusType.unknown,
    };
  }
}

/// Predicate used to filter discovered [ALLBlueHidInfo] descriptors.
typedef HidDeviceFilter = bool Function(ALLBlueHidInfo info);

/// Immutable HID device metadata returned by discovery and enumeration.
@immutable
final class ALLBlueHidInfo {
  const ALLBlueHidInfo({
    required this.id,
    required this.path,
    required this.vid,
    required this.pid,
    this.releaseNumber = 0,
    this.usagePage = 0,
    this.usage = 0,
    this.busType = HidBusType.unknown,
    this.serialNumber,
    this.manufacturer,
    this.product,
    this.maxInputReportLen = 0,
    this.maxOutputReportLen = 0,
    this.maxFeatureReportLen = 0,
  });

  final String id;
  final String path;
  final int vid;
  final int pid;
  final int releaseNumber;
  final int usagePage;
  final int usage;
  final HidBusType busType;
  final String? serialNumber;
  final String? manufacturer;
  final String? product;
  final int maxInputReportLen;
  final int maxOutputReportLen;
  final int maxFeatureReportLen;

  @override
  String toString() =>
      'ALLBlueHidInfo(id: $id, vid: 0x${vid.toRadixString(16)}, '
      'pid: 0x${pid.toRadixString(16)}, usagePage: 0x${usagePage.toRadixString(16)}, '
      'usage: 0x${usage.toRadixString(16)}, bus: ${busType.name})';
}

/// Discrete HID input report emitted by `watchInputReports()`.
///
/// [reportId] is always separated from [data]:
/// - `0` indicates an unnumbered report (`data` holds raw payload bytes).
/// - `1..255` indicates a numbered report (`data` holds payload bytes without
///   the report ID prefix byte).
@immutable
final class HidInputReport {
  const HidInputReport({required this.reportId, required this.data});

  /// Report ID (`0` = unnumbered, `1..255` = numbered).
  final int reportId;

  /// Payload bytes without any leading report ID byte.
  final Uint8List data;

  @override
  String toString() =>
      'HidInputReport(reportId: $reportId, len: ${data.length})';
}

/// Validates that [reportId] fits in `uint8_t` (`0..255`).
int validateHidReportId(int reportId) {
  if (reportId < 0 || reportId > 0xff) {
    throw ALLBlueHidInvalidArgException(
      'HID reportId must be in range 0..255, got $reportId',
    );
  }
  return reportId;
}

/// Normalizes a WebHID `receiveFeatureReport(reportId)` buffer into payload
/// bytes matching `allblue_hid_get_feature_report` framing.
///
/// - For `reportId == 0` (unnumbered), payload bytes are returned verbatim
///   without inserting or stripping a prefix byte.
/// - For `reportId in 1..255` (numbered), WebHID prefixes the returned
///   `DataView` with `reportId`; this strips the leading report ID byte so
///   native FFI and WebHID callers receive identical payload bytes.
Uint8List normalizeFeatureReportPayload(
  int reportId,
  Uint8List rawBytes, {
  int? maxLength,
}) {
  validateHidReportId(reportId);
  var payload = rawBytes;
  if (reportId != 0 && payload.isNotEmpty && payload[0] == reportId) {
    payload = Uint8List.sublistView(payload, 1);
  }
  if (maxLength != null) {
    if (maxLength < 0) {
      throw const ALLBlueHidInvalidArgException(
        'maxLength must be non-negative',
      );
    }
    if (payload.length > maxLength) {
      throw ALLBlueHidPacketTooBigException(
        'Feature report length ${payload.length} exceeds maxLength $maxLength',
      );
    }
  }
  return Uint8List.fromList(payload);
}

/// Formats an output or feature report for wire backends that require an
/// explicit report-ID byte prefix (`[reportId, ...payload]` when `reportId > 0`,
/// or `[...payload]` when `reportId == 0`).
Uint8List encodePrefixedHidReport(int reportId, Uint8List payload) {
  validateHidReportId(reportId);
  if (reportId == 0) {
    return Uint8List.fromList(payload);
  }
  final framed = Uint8List(payload.length + 1);
  framed[0] = reportId;
  framed.setRange(1, framed.length, payload);
  return framed;
}

/// Splits a raw report frame according to whether the device uses numbered
/// reports (`usesReportIds`).
HidInputReport decodeHidReportFrame(
  Uint8List rawFrame, {
  required bool usesReportIds,
}) {
  if (!usesReportIds) {
    return HidInputReport(
      reportId: 0,
      data: Uint8List.fromList(rawFrame),
    );
  }
  if (rawFrame.isEmpty) {
    throw const ALLBlueHidInvalidArgException(
      'Numbered HID report frame must include a leading report ID byte',
    );
  }
  return HidInputReport(
    reportId: rawFrame[0],
    data: Uint8List.fromList(Uint8List.sublistView(rawFrame, 1)),
  );
}
