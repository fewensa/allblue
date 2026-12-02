/// Unified transport selector matching `allblue_transport_t`.
enum Transport {
  /// Select all available transports.
  all(0),

  /// Bluetooth Low Energy (GATT).
  ble(1),

  /// Bluetooth Classic (RFCOMM SPP / Apple MFi).
  classic(2),

  /// Direct USB bulk or printer class transport.
  usb(3),

  /// Serial / UART transport.
  serial(4),

  /// TCP and UDP sockets.
  net(5);

  const Transport(this.code);

  /// Canonical C ABI integer selector.
  final int code;

  /// Converts a raw C ABI integer transport selector into [Transport].
  static Transport fromCode(int code) {
    return switch (code) {
      0 => Transport.all,
      1 => Transport.ble,
      2 => Transport.classic,
      3 => Transport.usb,
      4 => Transport.serial,
      5 => Transport.net,
      _ => throw ArgumentError.value(code, 'code', 'Unknown ALLBlue transport'),
    };
  }
}
