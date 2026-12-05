import 'dart:async';
import 'dart:ffi';
import 'package:ffi/ffi.dart';
import '../device.dart';
import '../exception.dart';
import 'bindings.dart';
import 'device_marshal.dart';
import 'library_loader.dart';

Stream<UsbHotplugEvent> watchUsbHotplug() {
  final library = AllblueNativeLibrary.instance;
  final open = library.library.lookupFunction<
      Int32 Function(Pointer<Pointer<Void>>),
      int Function(Pointer<Pointer<Void>>)>('allblue_usb_watch_hotplug');
  final next = library.library.lookupFunction<
      Int32 Function(Pointer<Void>, Uint32, Pointer<Int32>,
          Pointer<Pointer<AllblueDeviceNative>>),
      int Function(Pointer<Void>, int, Pointer<Int32>,
          Pointer<Pointer<AllblueDeviceNative>>)>('allblue_usb_hotplug_next');
  final close = library.library.lookupFunction<Void Function(Pointer<Void>),
      void Function(Pointer<Void>)>('allblue_usb_hotplug_close');
  late StreamController<UsbHotplugEvent> controller;
  Pointer<Void> handle = nullptr;
  Timer? timer;
  void dispose() {
    timer?.cancel();
    if (handle != nullptr) close(handle);
    handle = nullptr;
  }

  void poll(Timer _) {
    try {
      using((arena) {
        final kind = arena<Int32>();
        final device = arena<Pointer<AllblueDeviceNative>>();
        // Bound each turn so a burst still lets the listener pause or cancel.
        for (var i = 0; i < 32; i++) {
          final status = next(handle, 0, kind, device);
          if (status != 0) {
            throw ALLBlueException.fromStatus(
                status, library.lastErrorMessage());
          }
          if (device.value == nullptr) return;
          try {
            controller.add(UsbHotplugEvent(
                UsbHotplugKind.values[kind.value - 1],
                marshalNativeDevice(device.value)));
          } finally {
            library.bindings.devicesFree(device.value, 1);
          }
        }
      });
    } catch (e, stack) {
      dispose();
      controller.addError(e, stack);
      unawaited(controller.close());
    }
  }

  void start() {
    timer = Timer.periodic(const Duration(milliseconds: 16), poll);
  }

  controller = StreamController<UsbHotplugEvent>(
    onListen: () {
      using((arena) {
        final out = arena<Pointer<Void>>();
        final status = open(out);
        if (status != 0) {
          controller.addError(
              ALLBlueException.fromStatus(status, library.lastErrorMessage()));
          unawaited(controller.close());
          return;
        }
        handle = out.value;
        start();
      });
    },
    onPause: () => timer?.cancel(),
    onResume: start,
    onCancel: dispose,
  );
  return controller.stream;
}
