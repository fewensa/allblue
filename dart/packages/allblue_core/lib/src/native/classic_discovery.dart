import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../device.dart';
import '../options.dart';
import '../transport.dart';
import 'bindings.dart';
import 'device_marshal.dart';
import 'library_loader.dart';
import 'native_port.dart';
import 'port_callbacks.dart';

typedef _Detail = Void Function(Pointer<Void>, Pointer<Void>);
typedef _Complete = Void Function(Pointer<Void>);

Stream<ALLBlueDevice> discoverClassic(ClassicDiscoveryOptions options) {
  final controller = StreamController<ALLBlueDevice>();
  ReceivePort? messages;
  NativePort? target;
  Future<void>? startup;
  Future<void>? shutdown;
  var stopped = false;

  Future<void> cleanup() async {
    // Native startup and teardown can both use the Dart callback context.
    final pending = startup;
    if (pending != null) await pending;
    if (AllblueNativeLibrary.instance.usesOhosHost) {
      await target?.closeInWorker();
    } else {
      target?.close();
    }
    messages?.close();
    messages = null;
  }

  Future<void> stop() {
    stopped = true;
    return shutdown ??= cleanup();
  }

  void failed(Object error, StackTrace stack) {
    if (stopped) return;
    unawaited(stop());
    controller.addError(error, stack);
    unawaited(controller.close());
  }

  Future<void> startInIsolate(
      int cached, int complete, int post, int context) async {
    try {
      await _startClassicInIsolate(cached, complete, post, context);
    } catch (error, stack) {
      failed(error, stack);
    }
  }

  controller.onListen = () {
    try {
      final lib = AllblueNativeLibrary.instance;
      final port = ReceivePort();
      messages = port;
      port.listen((dynamic message) {
        if (stopped || message == -1) return;
        if (message == null) {
          unawaited(stop());
          unawaited(controller.close());
          return;
        }
        final fields = message as List<Object?>;
        final uuids = fields.skip(4).cast<String>();
        controller.add(ALLBlueDevice(
            id: fields[0]! as String,
            name: fields[1] as String?,
            transport: Transport.classic,
            detail: ClassicDetail(
                paired: fields[2] == 1,
                rssi: fields[3] == 0 ? null : fields[3] as int?,
                sppUuids: uuids.where(isDeviceUuid).toList(),
                mfiProtocols: uuids.where((s) => !isDeviceUuid(s)).toList())));
      });
      target = NativePort(lib.library, port.sendPort);
      final context = target!.context;
      final cached = options.includeCached ? 1 : 0;
      final complete = completeClassic.address;
      final post = postClassic.address;
      if (lib.usesOhosHost) {
        startup = startInIsolate(cached, complete, post, context.address);
      } else {
        _startClassic(cached, complete, post, context.address);
      }
    } catch (error, stack) {
      failed(error, stack);
    }
  };
  controller.onCancel = stop;
  return controller.stream;
}

// Create the worker closure here so it captures only sendable arguments.
Future<int> _startClassicInIsolate(
  int cached,
  int complete,
  int post,
  int context,
) =>
    Isolate.run(() => _startClassic(cached, complete, post, context));

int _startClassic(int cached, int complete, int post, int context) {
  final lib = AllblueNativeLibrary.instance;
  final start = lib.library.lookupFunction<
      Int32 Function(
        Uint8,
        Pointer<NativeFunction<_Complete>>,
        Pointer<Void>,
        Pointer<NativeFunction<_Detail>>,
        Pointer<Void>,
        Pointer<Pointer<AllblueDiscoverer>>,
      ),
      int Function(
        int,
        Pointer<NativeFunction<_Complete>>,
        Pointer<Void>,
        Pointer<NativeFunction<_Detail>>,
        Pointer<Void>,
        Pointer<Pointer<AllblueDiscoverer>>,
      )>('allblue_discover_classic');
  return using((arena) {
    final out = arena<Pointer<AllblueDiscoverer>>();
    lib.checkStatus(start(
      cached,
      Pointer.fromAddress(complete),
      nullptr,
      Pointer.fromAddress(post),
      Pointer.fromAddress(context),
      out,
    ));
    NativePort.attach(
        lib.library, context, out.value.cast(), 'allblue_discover_stop');
    return out.value.address;
  });
}
