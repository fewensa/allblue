import 'hid_device.dart';
import 'hid_info.dart';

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
