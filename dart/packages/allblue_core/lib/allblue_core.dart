/// Core Dart and Flutter runtime, models, and channel interfaces for ALLBlue.
library;

export 'src/access.dart' hide prepareOpenAccessForHost;
export 'src/accessory_event.dart';
export 'src/allblue_api.dart';
export 'src/ble_channel.dart';
export 'src/channel.dart';
export 'src/connection_state.dart';
export 'src/custom_driver.dart';
export 'src/device.dart';
export 'src/endpoint.dart';
export 'src/exception.dart';
export 'src/net.dart';
export 'src/net_info.dart';
export 'src/open_retry.dart' show OpenRetry, OpenCancelToken, HostOpenScope, TransientOpenFailure;
export 'src/options.dart';
export 'src/platform/accessory_stub.dart'
    if (dart.library.ffi) 'src/native/accessory.dart'
    show showNativeAccessoryPicker, watchNativeAccessories;
export 'src/platform/ble_state_stub.dart'
    if (dart.library.ffi) 'src/native/ble_observer.dart'
    show nativeBleAdapterState, nativeBleAdapterChanges;
export 'src/platform/custom_loopback_stub.dart'
    if (dart.library.ffi) 'src/native/custom_loopback.dart'
    show CustomLoopbackChannel;
export 'src/platform/net_stub.dart'
    if (dart.library.ffi) 'src/native/net_api.dart'
    show discoverNet, nativeNetInterfaces, WifiHotspot;
export 'src/platform/net_stub.dart'
    if (dart.library.ffi) 'src/native/process_network.dart'
    show ProcessNetworkBinding;
export 'src/platform/usb_hotplug_stub.dart'
    if (dart.library.ffi) 'src/native/usb_hotplug.dart' show watchUsbHotplug;
export 'src/runtime.dart';
export 'src/transport.dart';
export 'src/web_discovery_state.dart';
export 'src/write_mode.dart';
export 'src/write_report.dart';
