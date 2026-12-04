import 'dart:ffi';
import 'package:ffi/ffi.dart';
import '../device.dart';
import '../exception.dart';
import 'bindings.dart';
import 'library_loader.dart';

final class _Interface extends Struct {
  @Uint8()
  external int number;
  @Uint8()
  external int alternate;
  @Uint8()
  external int classCode;
  @Uint8()
  external int subclassCode;
  @Uint8()
  external int protocolCode;
  @Uint8()
  external int endpointCount;
}

final _interfaces = AllblueNativeLibrary.instance.library.lookupFunction<
    Int32 Function(Pointer<AllblueDeviceNative>, Pointer<Pointer<_Interface>>,
        Pointer<Size>),
    int Function(Pointer<AllblueDeviceNative>, Pointer<Pointer<_Interface>>,
        Pointer<Size>)>('allblue_device_usb_interfaces');

List<UsbInterfaceDescriptor> usbInterfaces(
        Pointer<AllblueDeviceNative> device) =>
    using((arena) {
      final items = arena<Pointer<_Interface>>();
      final count = arena<Size>();
      final status = _interfaces(device, items, count);
      if (status != 0) throw ALLBlueException.fromStatus(status);
      return List.unmodifiable(List.generate(count.value, (index) {
        final d = items.value[index];
        return UsbInterfaceDescriptor(d.number, d.alternate, d.classCode,
            d.subclassCode, d.protocolCode, d.endpointCount);
      }));
    });
