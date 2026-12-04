import 'dart:async';

import 'hid_device.dart';
import 'hid_exception.dart';

/// Bounds preparation, opening attempts and waits by a single total timeout.
final class HidOpenRetry {
  const HidOpenRetry(
      {required this.maxAttempts, required this.delay, required this.timeout});
  final int maxAttempts;
  final Duration delay;
  final Duration timeout;

  void validate() {
    const max = 0xffffffff;
    if (maxAttempts < 1 ||
        maxAttempts > max ||
        delay.isNegative ||
        delay.inMicroseconds > max * 1000 ||
        timeout.inMicroseconds <= 0 ||
        timeout.inMicroseconds > max * 1000) {
      throw const ALLBlueHidInvalidArgException(
          'Invalid open retry attempts, delay or timeout');
    }
  }
}

/// Cancellation of pending open operations. Returned channels remain owned by the caller.
final class HidOpenCancelToken {
  bool _cancelled = false;
  final _listeners = <void Function()>{};
  bool get isCancelled => _cancelled;

  void addListener(void Function() listener) {
    if (_cancelled) {
      listener();
    } else {
      _listeners.add(listener);
    }
  }

  void removeListener(void Function() listener) => _listeners.remove(listener);
  void cancel() {
    _cancelled = true;
    for (final notify in _listeners.toList()) {
      notify();
    }
    _listeners.clear();
  }
}

/// A host adapter marks a transient failure only at an acquisition boundary.
final class TransientHidOpenFailure implements Exception {
  const TransientHidOpenFailure(this.cause);
  final ALLBlueHidException cause;
}

/// One scope for the selected target, including access preparation and teardown
/// of a channel returned by a host operation after the caller cancelled.
final class HidHostOpenScope {
  HidHostOpenScope._(this.retry);
  final HidOpenRetry? retry;
  final _clock = Stopwatch()..start();
  final _result = Completer<ALLBlueHidDevice>();
  ALLBlueHidException? _stopped;
  Timer? _deadlineTimer, _waitTimer;
  Completer<void>? _waiter;
  static final _key = Object();

  static HidHostOpenScope? get current =>
      Zone.current[_key] as HidHostOpenScope?;

  static Future<ALLBlueHidDevice> run(
      HidOpenRetry? retry,
      HidOpenCancelToken? cancel,
      Future<ALLBlueHidDevice> Function() open) async {
    retry?.validate();
    final scope = HidHostOpenScope._(retry);
    void cancelled() =>
        scope._abort(const ALLBlueHidCancelledException('Open cancelled'));
    cancel?.addListener(cancelled);
    if (retry != null && !scope._result.isCompleted) {
      scope._deadlineTimer = Timer(retry.timeout, scope._timeout);
    }

    Future<void> start() async {
      try {
        scope.check();
        final channel = await open();
        try {
          scope.check();
        } on ALLBlueHidException {
          await channel.close();
          rethrow;
        }
        scope._result.complete(channel);
      } catch (error, stack) {
        if (!scope._result.isCompleted) {
          scope._result.completeError(error, stack);
        }
      }
    }

    unawaited(runZoned(start, zoneValues: {_key: scope}));
    try {
      return await scope._result.future;
    } finally {
      cancel?.removeListener(cancelled);
      scope._deadlineTimer?.cancel();
      scope._waitTimer?.cancel();
    }
  }

  void _timeout() =>
      _abort(const ALLBlueHidTimeoutException('Open deadline expired'));
  void _abort(ALLBlueHidException cause) {
    if (_result.isCompleted) return;
    _stopped = cause;
    _waitTimer?.cancel();
    _waiter?.complete();
    _waiter = null;
    _result.completeError(cause);
  }

  void check() {
    final elapsed = _clock.elapsed;
    final limit = retry?.timeout;
    if (limit != null && elapsed >= limit) {
      _timeout();
    }
    final cause = _stopped;
    if (cause != null) throw cause;
  }

  /// Retry only the host's acquire call on the same, already selected object.
  Future<T> acquire<T>(Future<T> Function() attempt) async {
    final max = retry?.maxAttempts ?? 1;
    for (var n = 1;; n++) {
      check();
      try {
        return await attempt();
      } on TransientHidOpenFailure catch (error) {
        check();
        if (n >= max) throw error.cause;
        final paused = _waiter = Completer<void>();
        _waitTimer = Timer(retry!.delay, paused.complete);
        await paused.future;
        _waiter = null;
      }
    }
  }
}
