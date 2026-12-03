/// Canonical status codes matching `allblue_status_t` (`-1` .. `-11`).
enum ErrorCode {
  invalidArg(-1),
  notFound(-2),
  permission(-3),
  timeout(-4),
  disconnected(-5),
  packetTooBig(-6),
  unsupported(-7),
  busy(-8),
  io(-9),
  internal(-10),
  cancelled(-11);

  const ErrorCode(this.code);

  /// Negative C ABI status code.
  final int code;

  /// Converts a negative C ABI status integer into [ErrorCode].
  static ErrorCode fromStatus(int status) {
    return switch (status) {
      -1 => ErrorCode.invalidArg,
      -2 => ErrorCode.notFound,
      -3 => ErrorCode.permission,
      -4 => ErrorCode.timeout,
      -5 => ErrorCode.disconnected,
      -6 => ErrorCode.packetTooBig,
      -7 => ErrorCode.unsupported,
      -8 => ErrorCode.busy,
      -9 => ErrorCode.io,
      -11 => ErrorCode.cancelled,
      _ => ErrorCode.internal,
    };
  }
}

typedef ALLBlueErrorCode = ErrorCode;

/// Base sealed exception hierarchy for all ALLBlue failures.
sealed class ALLBlueException implements Exception {
  const ALLBlueException(this.code, this.message);

  /// Canonical error classification.
  final ErrorCode code;

  /// Human-readable diagnostic message from native or Dart runtime.
  final String message;

  /// Constructs the typed subclass matching a non-zero C ABI status code.
  factory ALLBlueException.fromStatus(int status, [String message = '']) {
    final text = message.isEmpty ? 'ALLBlue error (status $status)' : message;
    return switch (status) {
      -1 => ALLBlueInvalidArgException(text),
      -2 => ALLBlueNotFoundException(text),
      -3 => ALLBluePermissionException(text),
      -4 => ALLBlueTimeoutException(text),
      -5 => ALLBlueDisconnectedException(text),
      -6 => ALLBluePacketTooBigException(text),
      -7 => ALLBlueUnsupportedException(text),
      -8 => ALLBlueBusyException(text),
      -9 => ALLBlueIoException(text),
      -11 => ALLBlueCancelledException(text),
      _ => ALLBlueInternalException(text),
    };
  }

  @override
  String toString() => '$runtimeType(${code.name}): $message';
}

final class ALLBlueInvalidArgException extends ALLBlueException {
  const ALLBlueInvalidArgException(String message)
      : super(ErrorCode.invalidArg, message);
}

final class ALLBlueNotFoundException extends ALLBlueException {
  const ALLBlueNotFoundException(String message)
      : super(ErrorCode.notFound, message);
}

final class ALLBluePermissionException extends ALLBlueException {
  const ALLBluePermissionException(String message)
      : super(ErrorCode.permission, message);
}

final class ALLBlueTimeoutException extends ALLBlueException {
  const ALLBlueTimeoutException(String message)
      : super(ErrorCode.timeout, message);
}

final class ALLBlueDisconnectedException extends ALLBlueException {
  const ALLBlueDisconnectedException(String message)
      : super(ErrorCode.disconnected, message);
}

final class ALLBluePacketTooBigException extends ALLBlueException {
  const ALLBluePacketTooBigException(String message)
      : super(ErrorCode.packetTooBig, message);
}

final class ALLBlueUnsupportedException extends ALLBlueException {
  const ALLBlueUnsupportedException(String message)
      : super(ErrorCode.unsupported, message);
}

final class ALLBlueBusyException extends ALLBlueException {
  const ALLBlueBusyException(String message) : super(ErrorCode.busy, message);
}

final class ALLBlueIoException extends ALLBlueException {
  const ALLBlueIoException(String message) : super(ErrorCode.io, message);
}

final class ALLBlueInternalException extends ALLBlueException {
  const ALLBlueInternalException(String message)
      : super(ErrorCode.internal, message);
}

final class ALLBlueCancelledException extends ALLBlueException {
  const ALLBlueCancelledException(String message)
      : super(ErrorCode.cancelled, message);
}
