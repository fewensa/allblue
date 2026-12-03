/// Canonical HID status codes matching `allblue_hid_status_t` (`-1` .. `-11`).
enum HidErrorCode {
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

  const HidErrorCode(this.code);

  /// Negative C ABI status code.
  final int code;

  /// Converts a negative C ABI status integer into [HidErrorCode].
  static HidErrorCode fromStatus(int status) {
    return switch (status) {
      -1 => HidErrorCode.invalidArg,
      -2 => HidErrorCode.notFound,
      -3 => HidErrorCode.permission,
      -4 => HidErrorCode.timeout,
      -5 => HidErrorCode.disconnected,
      -6 => HidErrorCode.packetTooBig,
      -7 => HidErrorCode.unsupported,
      -8 => HidErrorCode.busy,
      -9 => HidErrorCode.io,
      -11 => HidErrorCode.cancelled,
      _ => HidErrorCode.internal,
    };
  }
}

/// Base sealed exception hierarchy for all standalone `allblue_hid` failures.
sealed class ALLBlueHidException implements Exception {
  const ALLBlueHidException(this.code, this.message);

  /// Canonical HID error classification.
  final HidErrorCode code;

  /// Human-readable diagnostic message from native or WebHID runtime.
  final String message;

  /// Constructs the typed subclass matching a non-zero `allblue_hid_status_t`.
  factory ALLBlueHidException.fromStatus(int status, [String message = '']) {
    final text =
        message.isEmpty ? 'ALLBlue HID error (status $status)' : message;
    return switch (status) {
      -1 => ALLBlueHidInvalidArgException(text),
      -2 => ALLBlueHidNotFoundException(text),
      -3 => ALLBlueHidPermissionException(text),
      -4 => ALLBlueHidTimeoutException(text),
      -5 => ALLBlueHidDisconnectedException(text),
      -6 => ALLBlueHidPacketTooBigException(text),
      -7 => ALLBlueHidUnsupportedException(text),
      -8 => ALLBlueHidBusyException(text),
      -9 => ALLBlueHidIoException(text),
      -11 => ALLBlueHidCancelledException(text),
      _ => ALLBlueHidInternalException(text),
    };
  }

  @override
  String toString() => '$runtimeType(${code.name}): $message';
}

final class ALLBlueHidInvalidArgException extends ALLBlueHidException {
  const ALLBlueHidInvalidArgException(String message)
      : super(HidErrorCode.invalidArg, message);
}

final class ALLBlueHidNotFoundException extends ALLBlueHidException {
  const ALLBlueHidNotFoundException(String message)
      : super(HidErrorCode.notFound, message);
}

final class ALLBlueHidPermissionException extends ALLBlueHidException {
  const ALLBlueHidPermissionException(String message)
      : super(HidErrorCode.permission, message);
}

final class ALLBlueHidTimeoutException extends ALLBlueHidException {
  const ALLBlueHidTimeoutException(String message)
      : super(HidErrorCode.timeout, message);
}

final class ALLBlueHidDisconnectedException extends ALLBlueHidException {
  const ALLBlueHidDisconnectedException(String message)
      : super(HidErrorCode.disconnected, message);
}

final class ALLBlueHidPacketTooBigException extends ALLBlueHidException {
  const ALLBlueHidPacketTooBigException(String message)
      : super(HidErrorCode.packetTooBig, message);
}

final class ALLBlueHidUnsupportedException extends ALLBlueHidException {
  const ALLBlueHidUnsupportedException(String message)
      : super(HidErrorCode.unsupported, message);
}

final class ALLBlueHidBusyException extends ALLBlueHidException {
  const ALLBlueHidBusyException(String message)
      : super(HidErrorCode.busy, message);
}

final class ALLBlueHidIoException extends ALLBlueHidException {
  const ALLBlueHidIoException(String message) : super(HidErrorCode.io, message);
}

final class ALLBlueHidInternalException extends ALLBlueHidException {
  const ALLBlueHidInternalException(String message)
      : super(HidErrorCode.internal, message);
}

final class ALLBlueHidCancelledException extends ALLBlueHidException {
  const ALLBlueHidCancelledException(String message)
      : super(HidErrorCode.cancelled, message);
}
