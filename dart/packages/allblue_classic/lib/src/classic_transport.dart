import 'package:allblue_core/allblue_core.dart';

/// Standard Bluetooth Classic Serial Port Profile (SPP) UUID (`0x1101`).
const String kClassicSppUuid = '00001101-0000-1000-8000-00805f9b34fb';

/// Transport-scoped Bluetooth Classic entrypoint delegating to [ALLBlue].
abstract final class ALLBlueClassic {
  /// Presents the iOS system picker. Refresh devices and choose the exact ID after it returns.
  static Future<void> showAccessoryPicker(
          {Duration timeout = const Duration(seconds: 60)}) =>
      showNativeAccessoryPicker(timeout);

  /// Reports MFi attachment/removal. Cancel the subscription to release the observer.
  static Stream<AccessoryEvent> watchAccessories() => watchNativeAccessories();

  /// Opens a Bluetooth Classic RFCOMM SPP or Apple MFi channel.
  static Future<ALLBlueChannel> open(ClassicEndpoint endpoint) {
    return ALLBlue.open(endpoint);
  }

  /// Returns an immediate snapshot of paired/attached Bluetooth Classic devices.
  static Future<List<ALLBlueDevice>> devices({DeviceFilter? filter}) {
    return ALLBlue.devices(transport: Transport.classic, filter: filter);
  }

  /// Streams live Bluetooth Classic device arrivals until canceled.
  static Stream<ALLBlueDevice> discover({
    DeviceFilter? filter,
    int queueCapacity = 256,
    ClassicDiscoveryOptions? options,
  }) {
    return ALLBlue.discover(
      transport: Transport.classic,
      filter: filter,
      queueCapacity: queueCapacity,
      classic: options,
    );
  }
}
