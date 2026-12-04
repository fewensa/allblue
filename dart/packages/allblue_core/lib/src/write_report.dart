import 'dart:async';
import 'dart:typed_data';

import 'channel.dart';
import 'exception.dart';
import 'write_mode.dart';

enum WriteOutcome { success, failure, cancelled }

enum WriteConfirmation { driverAccepted, osAccepted, peerAcknowledged }

final class WriteReport {
  const WriteReport(
      {required this.outcome,
      required this.confirmation,
      required this.confirmedBytes,
      required this.submittedUnknownBytes,
      required this.unsubmittedBytes,
      required this.observesSubmission,
      this.error});
  final WriteOutcome outcome;
  final WriteConfirmation confirmation;
  final int confirmedBytes, unsubmittedBytes;
  final int? submittedUnknownBytes;
  final bool observesSubmission;
  final Object? error;

  void throwIfFailed() {
    final cause = error;
    if (cause != null) throw cause;
  }
}

abstract interface class WriteReportingChannel implements ALLBlueChannel {
  Future<WriteReport> writeReport(Uint8List data,
      {WriteMode mode = WriteMode.defaultMode, void Function()? onSubmitted});
  Future<void> cancelWrites();
}

extension ChannelWriteReporting on ALLBlueChannel {
  Future<WriteReport> writeReport(Uint8List data,
      {WriteMode mode = WriteMode.defaultMode, void Function()? onSubmitted}) {
    final channel = this;
    if (channel is WriteReportingChannel) {
      return channel.writeReport(data, mode: mode, onSubmitted: onSubmitted);
    }
    throw const ALLBlueUnsupportedException(
        'Driver does not provide write reports');
  }

  Future<void> cancelWrites() {
    final channel = this;
    if (channel is WriteReportingChannel) return channel.cancelWrites();
    throw const ALLBlueUnsupportedException(
        'Driver does not support write cancellation');
  }
}

/// A browser transport that can observe the host's per-frame submission.
abstract interface class FrameWriteDriver {
  WriteConfirmation get confirmation;
  Future<int> sendTrackedFrame(Uint8List bytes, void Function() submitted);
}

/// A submitted host transfer that failed after confirming a prefix.
final class FrameWriteFailure implements Exception {
  const FrameWriteFailure(this.confirmedBytes, this.error);
  final int confirmedBytes;
  final Object error;
}

/// One managed write. The sender records the submitted packet before awaiting
/// its host result and confirms only bytes accepted at the configured level.
final class WriteProgress {
  WriteProgress._(this.length, this.confirmation, this.observesSubmission,
      this._onSubmitted);
  final int length;
  /// The resolved host level when a per-write target selects the response mode.
  WriteConfirmation confirmation;
  final bool observesSubmission;
  final void Function()? _onSubmitted;
  final _cancelled = Completer<void>();
  final _result = Completer<WriteReport>();
  int _submitted = 0, _confirmed = 0;
  bool _unknown = false, _signalled = false, _finished = false;
  bool get isCancelled => _cancelled.isCompleted;
  Future<void> get cancelled => _cancelled.future;

  void check() {
    if (isCancelled) {
      throw const ALLBlueCancelledException('Channel writes cancelled');
    }
  }

  void submit(int count) {
    check();
    RangeError.checkValueInInterval(count, 0, length - _submitted);
    _submitted += count;
  }

  void submitted() {
    if (_finished ||
        _signalled ||
        !observesSubmission ||
        _submitted != length) {
      return;
    }
    _signalled = true;
    final callback = _onSubmitted;
    if (callback != null) Zone.current.runGuarded(callback);
  }

  void confirm(int count) {
    RangeError.checkValueInInterval(count, 0, _submitted - _confirmed);
    _confirmed += count;
  }

  void knownSubmission() {
    _unknown = false;
  }

  void ambiguousSubmission() {
    _unknown = true;
  }

  Future<void> sendFrame(Uint8List bytes, FrameWriteDriver? tracked,
      Future<void> Function(Uint8List) legacy) async {
    check();
    if (tracked == null) {
      submit(bytes.length);
      _unknown = true;
      await legacy(bytes);
      _unknown = false;
      confirm(bytes.length);
      return;
    }
    late int count;
    try {
      count = await tracked.sendTrackedFrame(bytes, () {
        submit(bytes.length);
        submitted();
      });
    } on FrameWriteFailure catch (failure) {
      confirm(failure.confirmedBytes);
      throw failure.error;
    }
    confirm(count);
    if (count != bytes.length) {
      throw const ALLBlueIoException('Incomplete host transfer');
    }
  }

  void _finish(Object? error) {
    if (_finished) return;
    _finished = true;
    _result.complete(WriteReport(
        outcome: error == null
            ? WriteOutcome.success
            : error is ALLBlueCancelledException
                ? WriteOutcome.cancelled
                : WriteOutcome.failure,
        confirmation: confirmation,
        confirmedBytes: _confirmed,
        submittedUnknownBytes: _unknown ? null : _submitted - _confirmed,
        unsubmittedBytes: length - _submitted,
        observesSubmission: observesSubmission,
        error: error));
  }
}

/// Orders managed writes on a single channel. Admission is synchronous with the
/// public call so a cutoff includes writes awaiting an earlier host operation.
final class ChannelWriteQueue {
  final _pending = <WriteProgress>{};
  Future<void> _tail = Future.value();

  Future<WriteReport> run(
      Uint8List data, Future<void> Function(Uint8List, WriteProgress) send,
      {required WriteConfirmation confirmation,
      required bool observesSubmission,
      void Function()? onSubmitted}) {
    final bytes = Uint8List.fromList(data);
    final p = WriteProgress._(
        bytes.length, confirmation, observesSubmission, onSubmitted);
    _pending.add(p);
    _tail = _tail.then((_) async {
      try {
        p.check();
        await send(bytes, p);
        p.check();
        p._finish(null);
      } catch (error) {
        p._finish(p.isCancelled
            ? const ALLBlueCancelledException('Channel writes cancelled')
            : error);
      } finally {
        _pending.remove(p);
      }
    });
    return p._result.future;
  }

  void cancel() =>
      stop(const ALLBlueCancelledException('Channel writes cancelled'));

  void stop(ALLBlueException cause) {
    for (final p in _pending) {
      if (!p.isCancelled) {
        p._cancelled.complete();
        p._finish(cause);
      }
    }
  }

  Future<void> get idle => _tail;
}
