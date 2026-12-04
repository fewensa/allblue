part of 'web_hid_driver.dart';

/// Implement when the host can identify submission separately from completion.
abstract interface class WebHidTrackedOutput {
  Future<void> sendTrackedReport(
      int id, Uint8List payload, void Function() submitted);
}

final class _OutputWrite {
  _OutputWrite(this.length, this.tracked);
  final int length;
  final bool tracked;
  final done = Completer<HidWriteReport>();
  bool attempted = false, submitted = false;

  void finish([Object? error]) {
    if (done.isCompleted) return;
    done.complete(HidWriteReport(
        outcome: error == null
            ? HidWriteOutcome.success
            : error is ALLBlueHidCancelledException
                ? HidWriteOutcome.cancelled
                : HidWriteOutcome.failure,
        confirmation: tracked
            ? HidWriteConfirmation.osAccepted
            : HidWriteConfirmation.driverAccepted,
        confirmedBytes: error == null ? length : 0,
        submittedUnknownBytes: error == null || !attempted
            ? 0
            : submitted
                ? length
                : null,
        unsubmittedBytes: error != null && !attempted ? length : 0,
        observesSubmission: tracked,
        error: error));
  }
}

final class _WebOutputQueue {
  final pending = <_OutputWrite>{};
  Future<void> tail = Future.value();

  Future<HidWriteReport> write(
      WebHidDeviceAdapter adapter,
      int id,
      Uint8List payload,
      void Function() requireOpen,
      void Function()? onSubmitted) {
    final bytes = Uint8List.fromList(payload);
    final tracked =
        adapter is WebHidTrackedOutput ? adapter as WebHidTrackedOutput : null;
    final entry = _OutputWrite(bytes.length, tracked != null);
    pending.add(entry);
    tail = tail.then((_) async {
      try {
        if (entry.done.isCompleted) return;
        requireOpen();
        if (tracked == null) {
          entry.attempted = true;
          await adapter.sendReport(id, bytes);
        } else {
          await tracked.sendTrackedReport(id, bytes, () {
            if (entry.done.isCompleted || entry.submitted) return;
            entry.attempted = true;
            entry.submitted = true;
            if (onSubmitted != null) Zone.current.runGuarded(onSubmitted);
          });
        }
        entry.finish();
      } catch (error) {
        entry.finish(error);
      } finally {
        pending.remove(entry);
      }
    });
    return entry.done.future;
  }

  void stop(ALLBlueHidException cause) {
    for (final entry in pending) {
      entry.finish(cause);
    }
  }
}
