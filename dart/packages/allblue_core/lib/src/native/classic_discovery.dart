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
import 'port_callbacks.dart';

typedef _Detail = Void Function(Pointer<Void>, Pointer<Void>);
typedef _Complete = Void Function(Pointer<Void>);

final class _Port extends Struct {
  @Int64()
  external int port;
  external Pointer<NativeFunction<Int8 Function(Int64, Pointer<Dart_CObject>)>>
      post;
}

Stream<ALLBlueDevice> discoverClassic(ClassicDiscoveryOptions options) {
  final controller = StreamController<ALLBlueDevice>();
  ReceivePort? messages;
  Pointer<_Port> context = nullptr;
  Pointer<AllblueDiscoverer> scan = nullptr;
  Future<void>? startup;
  Future<void>? shutdown;
  var stopped = false;

  Future<void> cleanup() async {
    // Native startup and teardown can both use the Dart callback context.
    final pending = startup;
    if (pending != null) await pending;
    final handle = scan;
    scan = nullptr;
    if (handle != nullptr) {
      final lib = AllblueNativeLibrary.instance;
      if (lib.usesOhosHost) {
        await _stopClassicInIsolate(handle.address);
      } else {
        lib.bindings.discoverStop(handle);
      }
    }
    if (context != nullptr) {
      calloc.free(context);
      context = nullptr;
    }
  }

  Future<void> stop() {
    stopped = true;
    messages?.close();
    messages = null;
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
      scan = Pointer.fromAddress(
        await _startClassicInIsolate(cached, complete, post, context),
      );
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
      context = calloc<_Port>();
      context.ref
        ..port = port.sendPort.nativePort
        ..post = NativeApi.postCObject;
      final cached = options.includeCached ? 1 : 0;
      final complete = completeClassic.address;
      final post = postClassic.address;
      if (lib.usesOhosHost) {
        startup = startInIsolate(cached, complete, post, context.address);
      } else {
        scan = Pointer.fromAddress(
          _startClassic(cached, complete, post, context.address),
        );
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

Future<void> _stopClassicInIsolate(int address) => Isolate.run(() {
      AllblueNativeLibrary.instance.bindings.discoverStop(
        Pointer.fromAddress(address),
      );
    });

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
    return out.value.address;
  });
}
