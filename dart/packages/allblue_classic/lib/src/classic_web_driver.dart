import 'package:allblue_core/allblue_core.dart';

/// Web runtime guard for Bluetooth Classic.
///
/// Browsers do not expose Bluetooth Classic RFCOMM SPP or Apple MFi APIs; every
/// method throws an explicit [UnsupportedError].
final class ClassicWebDriver implements ALLBlueRuntime {
  const ClassicWebDriver();

  static const String _unsupportedMessage =
      'Bluetooth Classic (RFCOMM SPP / Apple MFi) is not supported on Flutter Web.';

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) {
    throw UnsupportedError(_unsupportedMessage);
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) {
    throw UnsupportedError(_unsupportedMessage);
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    throw UnsupportedError(_unsupportedMessage);
  }
}
