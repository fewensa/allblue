import 'dart:async';

import 'channel.dart';
import 'exception.dart';

/// Bounds preparation, opening attempts and waits by a single total timeout.
final class OpenRetry {
  const OpenRetry(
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
      throw const ALLBlueInvalidArgException(
          'Invalid open retry attempts, delay or timeout');
    }
  }
}

/// Cancellation of pending open operations. Returned channels remain owned by the caller.
final class OpenCancelToken {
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
final class TransientOpenFailure implements Exception {
  const TransientOpenFailure(this.cause);
  final ALLBlueException cause;
}

/// One scope for the selected target, including access preparation and teardown
/// of a channel returned by a host operation after the caller cancelled.
final class HostOpenScope {
  HostOpenScope._(this.retry);
  final OpenRetry? retry;
  final _clock = Stopwatch()..start();
  final _result = Completer<ALLBlueChannel>();
  ALLBlueException? _stopped;
  Timer? _deadlineTimer, _attemptTimer, _waitTimer;
  Completer<void>? _waiter;
  Duration? _attemptDeadline;
  static final _key = Object();

  static HostOpenScope? get current => Zone.current[_key] as HostOpenScope?;

  static Future<ALLBlueChannel> run(OpenRetry? retry, OpenCancelToken? cancel,
      Future<ALLBlueChannel> Function() open) async {
    retry?.validate();
    final scope = HostOpenScope._(retry);
    void cancelled() =>
        scope._abort(const ALLBlueCancelledException('Open cancelled'));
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
        } on ALLBlueException {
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
      scope._attemptTimer?.cancel();
      scope._waitTimer?.cancel();
    }
  }

  void _timeout() =>
      _abort(const ALLBlueTimeoutException('Open deadline expired'));
  void _abort(ALLBlueException cause) {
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
    final attempt = _attemptDeadline;
    if ((limit != null && elapsed >= limit) ||
        (attempt != null && elapsed >= attempt)) {
      _timeout();
    }
    final cause = _stopped;
    if (cause != null) throw cause;
  }

  /// Retry only the host's acquire call on the same, already selected object.
  Future<T> acquire<T>(Future<T> Function() attempt,
      {Duration? attemptTimeout}) async {
    final max = retry?.maxAttempts ?? 1;
    for (var n = 1;; n++) {
      check();
      if (attemptTimeout != null && attemptTimeout > Duration.zero) {
        _attemptDeadline = _clock.elapsed + attemptTimeout;
        _attemptTimer = Timer(attemptTimeout, _timeout);
      }
      try {
        return await attempt();
      } on TransientOpenFailure catch (error) {
        check();
        if (n >= max) throw error.cause;
        _attemptTimer?.cancel();
        _attemptDeadline = null;
        final paused = _waiter = Completer<void>();
        _waitTimer = Timer(retry!.delay, paused.complete);
        await paused.future;
        _waiter = null;
      }
    }
  }
}
