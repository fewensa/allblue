import 'package:allblue_core/allblue_core.dart';

/// Transport-scoped USB entrypoint delegating to the active [ALLBlue] runtime.
abstract final class ALLBlueUsb {
  /// Observe Android USB attach, grant, and detach for the selected attachment.
  static Stream<UsbHotplugEvent> watchHotplug() => watchUsbHotplug();

  /// Opens a direct USB bulk channel to [endpoint].
  static Future<ALLBlueChannel> open(UsbEndpoint endpoint) {
    return ALLBlue.open(endpoint);
  }

  /// Returns an immediate snapshot of attached USB devices.
  static Future<List<ALLBlueDevice>> devices({DeviceFilter? filter}) {
    return ALLBlue.devices(transport: Transport.usb, filter: filter);
  }

  /// Streams live USB hotplug arrivals until canceled.
  static Stream<ALLBlueDevice> discover({
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    return ALLBlue.discover(
      transport: Transport.usb,
      filter: filter,
      queueCapacity: queueCapacity,
    );
  }
}
