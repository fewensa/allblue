final class ClassicDiscoveryOptions {
  const ClassicDiscoveryOptions({this.includeCached = true});
  final bool includeCached;
}

enum BleServiceSelectionOrder { auto, declarationOrder }

enum ZeroLengthInPolicy { ignore, emitEmptyPacket, closeStream }

enum OverflowPolicy { defaultPolicy, block, dropOldest, dropNewest }

/// BLE GATT preset profiles matching `allblue_ble_profile_t`.
enum BleProfile {
  /// Automatically probe known GATT profiles.
  auto(0),

  /// Built-in IVT FF00/FF01/FF02/FF03 profile.
  ivtFf00(1),

  /// Built-in FSC UART GATT profile.
  fscUart(2),

  /// User-supplied custom GATT UUIDs.
  custom(1000);

  const BleProfile(this.code);

  /// Canonical C ABI integer selector.
  final int code;
}

/// USB driver backend selection matching `allblue_usb_backend_t`.
enum UsbBackend {
  /// Automatically probe platform-preferred backend.
  auto(0),

  /// Windows inbox `usbprint.sys` bidirectional printer pipe.
  usbPrint(1),

  /// Windows WinUSB / Linux usbfs / macOS IOKit native interface.
  winUsb(2),

  /// Explicit libusb-1.0 backend.
  libusb(3);

  const UsbBackend(this.code);

  /// Canonical C ABI integer selector.
  final int code;
}

/// Serial UART parity bit configuration.
enum SerialParity {
  none(0),
  odd(1),
  even(2);

  const SerialParity(this.code);

  /// Canonical C ABI byte value.
  final int code;
}

/// Serial UART stop bits configuration.
enum SerialStopBits {
  one(1),
  two(2);

  const SerialStopBits(this.code);

  /// Canonical C ABI byte value.
  final int code;
}

/// Serial UART flow control configuration.
enum SerialFlowControl {
  none(0),
  rtsCts(1),
  xonXoff(2);

  const SerialFlowControl(this.code);

  /// Canonical C ABI byte value.
  final int code;
}
