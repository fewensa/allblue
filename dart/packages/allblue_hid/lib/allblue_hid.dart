/// Standalone cross-platform HID report SDK backed by `liballblue_hid` and WebHID.
library;

export 'src/hid_device.dart';
export 'src/hid_exception.dart';
export 'src/hid_info.dart';
export 'src/hid_runtime.dart';
export 'src/hid_write_report.dart';
export 'src/platform/custom_hid_loopback_stub.dart'
    if (dart.library.ffi) 'src/ffi/custom_hid_loopback.dart'
    show CustomHidLoopbackDevice;
export 'src/web/web_hid_driver.dart';
export 'src/hid_open_retry.dart' show HidOpenRetry, HidOpenCancelToken;
