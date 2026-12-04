import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../hid_device.dart';
import '../hid_exception.dart';
import '../hid_open_retry.dart';
import 'hid_bindings.dart';
import 'hid_library_loader.dart';

final class _Control extends Opaque {}

final class _Retry extends Struct {
  @Uint32()
  external int structSize;
  @Uint32()
  external int maxAttempts;
  @Uint32()
  external int delayMs;
  @Uint32()
  external int timeoutMs;
}

Future<ALLBlueHidDevice> withHidOpenControl(
    HidOpenRetry? retry,
    HidOpenCancelToken? token,
    Future<ALLBlueHidDevice> Function(int control) open) async {
  retry?.validate();
  if (token?.isCancelled ?? false) {
    throw const ALLBlueHidCancelledException('HID open cancelled');
  }
  if (retry == null && token == null) return open(0);
  final lib = AllblueHidNativeLibrary.instance;
  final dll = lib.library;
  if (!dll.providesSymbol('allblue_hid_open_control_new')) {
    throw const ALLBlueHidUnsupportedException(
        'Native HID open control unavailable');
  }
  final create = dll.lookupFunction<
      Int32 Function(Pointer<_Retry>, Pointer<Pointer<_Control>>),
      int Function(Pointer<_Retry>,
          Pointer<Pointer<_Control>>)>('allblue_hid_open_control_new');
  final cancel = dll.lookupFunction<Void Function(Pointer<_Control>),
      void Function(Pointer<_Control>)>('allblue_hid_open_control_cancel');
  final free = dll.lookupFunction<Void Function(Pointer<_Control>),
      void Function(Pointer<_Control>)>('allblue_hid_open_control_free');
  final control = using((arena) {
    final out = arena<Pointer<_Control>>();
    Pointer<_Retry> policy = nullptr;
    if (retry != null) {
      policy = arena<_Retry>();
      policy.ref
        ..structSize = sizeOf<_Retry>()
        ..maxAttempts = retry.maxAttempts
        ..delayMs = (retry.delay.inMicroseconds + 999) ~/ 1000
        ..timeoutMs = (retry.timeout.inMicroseconds + 999) ~/ 1000;
    }
    lib.checkStatus(create(policy, out));
    return out.value;
  });
  void stop() => cancel(control);
  token?.addListener(stop);
  try {
    final device = await open(control.address);
    if (token?.isCancelled ?? false) {
      await device.close();
      throw const ALLBlueHidCancelledException('HID open cancelled');
    }
    return device;
  } finally {
    token?.removeListener(stop);
    free(control);
  }
}

/// Only scalar arguments cross the isolate boundary. The owner keeps the
/// control and any borrowed Android descriptor live until this call returns.
Future<int> openHidNative(int controlAddress,
        {String? path, int? fd, int interfaceNumber = 0}) =>
    Isolate.run(() => using((arena) {
          final lib = AllblueHidNativeLibrary.instance;
          final out = arena<Pointer<AllblueHidDevice>>();
          final control = Pointer<_Control>.fromAddress(controlAddress);
          if (path != null) {
            final key = path.toNativeUtf8(allocator: arena);
            if (control == nullptr) {
              lib.checkStatus(lib.bindings.open(key, out));
            } else {
              final open = lib.library.lookupFunction<
                      Int32 Function(Pointer<Utf8>, Pointer<_Control>,
                          Pointer<Pointer<AllblueHidDevice>>),
                      int Function(Pointer<Utf8>, Pointer<_Control>,
                          Pointer<Pointer<AllblueHidDevice>>)>(
                  'allblue_hid_open_with_control');
              lib.checkStatus(open(key, control, out));
            }
          } else if (control == nullptr) {
            lib.checkStatus(
                lib.bindings.openAndroidFd(fd!, interfaceNumber, out));
          } else {
            final open = lib.library.lookupFunction<
                    Int32 Function(Int32, Uint8, Pointer<_Control>,
                        Pointer<Pointer<AllblueHidDevice>>),
                    int Function(int, int, Pointer<_Control>,
                        Pointer<Pointer<AllblueHidDevice>>)>(
                'allblue_hid_open_android_fd_with_control');
            lib.checkStatus(open(fd!, interfaceNumber, control, out));
          }
          return out.value.address;
        }));
