import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'package:ffi/ffi.dart';
import '../accessory_event.dart';
import '../exception.dart';
import 'bindings.dart';
import 'device_marshal.dart';
import 'library_loader.dart';

Future<void> showNativeAccessoryPicker(Duration timeout) async {
  final ms = timeout.inMilliseconds;
  if (ms < 1 || ms > 0xffffffff) {
    throw ArgumentError.value(timeout, 'timeout');
  }
  await Isolate.run(() {
    final lib = AllblueNativeLibrary.instance;
    if (!lib.library.providesSymbol('allblue_classic_show_accessory_picker') &&
        !Platform.isIOS) {
      throw const ALLBlueUnsupportedException(
          'ExternalAccessory picker requires iOS');
    }
    final pick = lib.library
        .lookupFunction<Int32 Function(Uint32), int Function(int)>(
            'allblue_classic_show_accessory_picker');
    lib.checkStatus(pick(ms));
  });
}

Stream<AccessoryEvent> watchNativeAccessories() {
  final events = StreamController<AccessoryEvent>();
  Timer? timer;
  void Function()? release;
  void close() {
    timer?.cancel();
    release?.call();
    release = null;
  }

  events.onListen = () {
    try {
      final lib = AllblueNativeLibrary.instance;
      if (!lib.library.providesSymbol('allblue_classic_watch_accessories') &&
          !Platform.isIOS &&
          !Platform.isMacOS) {
        throw const ALLBlueUnsupportedException(
            'This host has no ExternalAccessory notifications');
      }
      final open = lib.library.lookupFunction<
          Int32 Function(Pointer<Pointer<Void>>),
          int Function(
              Pointer<Pointer<Void>>)>('allblue_classic_watch_accessories');
      final next = lib.library.lookupFunction<
              Int32 Function(Pointer<Void>, Uint8, Pointer<Uint8>,
                  Pointer<Pointer<AllblueDeviceNative>>),
              int Function(Pointer<Void>, int, Pointer<Uint8>,
                  Pointer<Pointer<AllblueDeviceNative>>)>(
          'allblue_classic_accessory_next');
      final free = lib.library.lookupFunction<Void Function(Pointer<Void>),
          void Function(Pointer<Void>)>('allblue_classic_accessory_free');
      final watcher = using((arena) {
        final out = arena<Pointer<Void>>();
        lib.checkStatus(open(out));
        return out.value;
      });
      release = () => free(watcher);
      timer = Timer.periodic(const Duration(milliseconds: 20), (_) {
        if (events.isPaused) return;
        try {
          using((arena) {
            final attached = arena<Uint8>();
            final device = arena<Pointer<AllblueDeviceNative>>();
            for (var i = 0; i < 32; i++) {
              lib.checkStatus(next(watcher, 0, attached, device));
              if (device.value == nullptr) return;
              try {
                events.add(AccessoryEvent(
                    attached: attached.value != 0,
                    device: marshalNativeDevice(device.value)));
              } finally {
                lib.bindings.devicesFree(device.value, 1);
              }
            }
          });
        } catch (e, stack) {
          close();
          events.addError(e, stack);
          unawaited(events.close());
        }
      });
    } catch (e, stack) {
      close();
      events.addError(e, stack);
      unawaited(events.close());
    }
  };
  events.onCancel = close;
  return events.stream;
}
