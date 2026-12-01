import 'package:allblue_core/allblue_core.dart';

/// Transport-scoped Serial / UART entrypoint delegating to [ALLBlue].
abstract final class ALLBlueSerial {
  /// Opens a Serial / UART byte channel to [endpoint].
  static Future<ALLBlueChannel> open(SerialEndpoint endpoint) {
    return ALLBlue.open(endpoint);
  }

  /// Returns an immediate snapshot of attached serial / UART ports.
  static Future<List<ALLBlueDevice>> devices({DeviceFilter? filter}) {
    return ALLBlue.devices(transport: Transport.serial, filter: filter);
  }

  /// Streams live serial port hotplug arrivals until canceled.
  static Stream<ALLBlueDevice> discover({
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    return ALLBlue.discover(
      transport: Transport.serial,
      filter: filter,
      queueCapacity: queueCapacity,
    );
  }
}
