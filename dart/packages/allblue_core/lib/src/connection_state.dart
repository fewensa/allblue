/// Connection lifecycle state of an [ALLBlueChannel].
enum ConnectionState {
  /// Transport handshake or connection establishment is in progress.
  connecting(0),

  /// Channel is open and ready for I/O.
  connected(1),

  /// Graceful shutdown is in progress.
  disconnecting(2),

  /// Channel is closed or peer disconnected.
  disconnected(3);

  const ConnectionState(this.code);

  /// Canonical C ABI integer selector matching `allblue_conn_state_t`.
  final int code;

  /// Converts a raw C ABI integer state code into [ConnectionState].
  static ConnectionState fromCode(int code) {
    return switch (code) {
      0 => ConnectionState.connecting,
      1 => ConnectionState.connected,
      2 => ConnectionState.disconnecting,
      3 => ConnectionState.disconnected,
      _ => ConnectionState.disconnected,
    };
  }
}
