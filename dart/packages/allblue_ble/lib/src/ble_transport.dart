import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/allblue_core.dart'
    if (dart.library.js_interop) 'web/ble_state_web.dart' as adapter;

/// Canonical GATT service and characteristic UUIDs matching `allblue-ble`.
abstract final class BleGattProfileUuids {
  /// IVT FF00 service UUID.
  static const String ivtService = '0000ff00-0000-1000-8000-00805f9b34fb';

  /// IVT FF01 inbound notify characteristic UUID.
  static const String ivtNotify = '0000ff01-0000-1000-8000-00805f9b34fb';

  /// IVT FF02 outbound write characteristic UUID.
  static const String ivtWrite = '0000ff02-0000-1000-8000-00805f9b34fb';

  /// IVT FF03 flow-control notify characteristic UUID.
  static const String ivtFlow = '0000ff03-0000-1000-8000-00805f9b34fb';

  /// FSC UART service UUID.
  static const String fscService = '49535343-fe7d-4ae5-8fa9-9fafd205e455';

  /// FSC UART outbound write characteristic UUID.
  static const String fscWrite = '49535343-8841-43f4-a8d4-ecbe34729bb3';

  /// FSC UART inbound notify characteristic UUID.
  static const String fscNotify = '49535343-1e4d-4bd9-ba61-23c647249616';

  /// Nordic UART Service UUID.
  static const String nusService = '6e400001-b5a3-f393-e0a9-e50e24dcca9e';

  /// Nordic UART outbound write characteristic UUID.
  static const String nusWrite = '6e400002-b5a3-f393-e0a9-e50e24dcca9e';

  /// Nordic UART inbound notify characteristic UUID.
  static const String nusNotify = '6e400003-b5a3-f393-e0a9-e50e24dcca9e';
}

/// Transport-scoped BLE entrypoint delegating to the active [ALLBlue] runtime.
abstract final class ALLBlueBle {
  static Future<BleAdapterState> adapterState() =>
      adapter.nativeBleAdapterState();
  static Stream<BleAdapterState> watchAdapterState() =>
      adapter.nativeBleAdapterChanges();

  /// Opens a BLE GATT channel to [endpoint].
  static Future<ALLBlueChannel> open(BleEndpoint endpoint) {
    return ALLBlue.open(endpoint);
  }

  /// Returns an immediate snapshot of discovered BLE peripherals.
  static Future<List<ALLBlueDevice>> devices({DeviceFilter? filter}) {
    return ALLBlue.devices(transport: Transport.ble, filter: filter);
  }

  /// Streams live BLE peripheral advertisements until canceled.
  static Stream<ALLBlueDevice> discover({
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    return ALLBlue.discover(
      transport: Transport.ble,
      filter: filter,
      queueCapacity: queueCapacity,
    );
  }
}
