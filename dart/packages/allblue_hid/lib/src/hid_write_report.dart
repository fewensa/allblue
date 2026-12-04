import 'dart:typed_data';

import 'hid_device.dart';
import 'hid_exception.dart';

enum HidWriteOutcome { success, failure, cancelled }

enum HidWriteConfirmation { driverAccepted, osAccepted, peerAcknowledged }

/// Counts exclude the report ID and any platform padding.
final class HidWriteReport {
  const HidWriteReport(
      {required this.outcome,
      required this.confirmation,
      required this.confirmedBytes,
      required this.submittedUnknownBytes,
      required this.unsubmittedBytes,
      required this.observesSubmission,
      this.error});
  final HidWriteOutcome outcome;
  final HidWriteConfirmation confirmation;
  final int confirmedBytes, unsubmittedBytes;
  final int? submittedUnknownBytes;
  final bool observesSubmission;
  final Object? error;
  int writtenOrThrow() {
    final cause = error;
    if (cause != null) throw cause;
    return confirmedBytes;
  }
}

abstract interface class HidOutputReportingDevice implements ALLBlueHidDevice {
  Future<HidWriteReport> writeReport(int reportId, Uint8List payload,
      {void Function()? onSubmitted});
  Future<void> cancelWrites();
}

extension HidOutputReporting on ALLBlueHidDevice {
  Future<HidWriteReport> writeReport(int reportId, Uint8List payload,
      {void Function()? onSubmitted}) {
    final device = this;
    if (device is HidOutputReportingDevice) {
      return device.writeReport(reportId, payload, onSubmitted: onSubmitted);
    }
    throw const ALLBlueHidUnsupportedException(
        'Device does not expose output write reports');
  }

  Future<void> cancelWrites() {
    final device = this;
    if (device is HidOutputReportingDevice) return device.cancelWrites();
    throw const ALLBlueHidUnsupportedException(
        'Device does not expose output cancellation');
  }
}
