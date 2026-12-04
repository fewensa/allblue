import '../device.dart';
import '../exception.dart';

Stream<UsbHotplugEvent> watchUsbHotplug() =>
    Stream.error(ALLBlueException.fromStatus(-7, 'Android UsbManager unavailable'));
