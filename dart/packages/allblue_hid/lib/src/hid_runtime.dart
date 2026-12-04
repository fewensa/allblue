import 'hid_device.dart';
import 'hid_info.dart';
import 'hid_open_retry.dart';

/// Pluggable backend runtime backing [ALLBlueHidDevice] static operations.
abstract interface class ALLBlueHidRuntime {
  Future<List<ALLBlueHidInfo>> devices({HidDeviceFilter? filter});

  Stream<ALLBlueHidInfo> discover({
    HidDeviceFilter? filter,
    int queueCapacity = 256,
  });

  Future<ALLBlueHidDevice> open(ALLBlueHidInfo info);

  Future<ALLBlueHidDevice> openPath(String deviceIdOrPath);
}

abstract interface class HidDiscoveryStateRuntime {
  Future<bool> isDiscovering();
  Stream<bool> watchDiscoveryState();
}

/// Runtime that applies the shared native retry policy to one selected HID collection.
abstract interface class HidNativeOpenRuntime {
  Future<ALLBlueHidDevice> openSelected(
      String path, HidOpenRetry? retry, HidOpenCancelToken? token);
  Future<ALLBlueHidDevice> openGrantedFd(int fd, int interfaceNumber,
      HidOpenRetry? retry, HidOpenCancelToken? token);
}
