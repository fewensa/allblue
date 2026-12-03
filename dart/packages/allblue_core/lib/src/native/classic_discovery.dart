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

typedef _Detail = Void Function(Pointer<Void>, Pointer<Void>);
typedef _Complete = Void Function(Pointer<Void>);
@Native<_Detail>(
    symbol: 'allblue_dart_post_classic',
    assetId: 'package:allblue_core/packet_port')
external void _postClassic(Pointer<Void> device, Pointer<Void> ctx);
@Native<_Complete>(
    symbol: 'allblue_dart_complete_classic',
    assetId: 'package:allblue_core/packet_port')
external void _complete(Pointer<Void> ctx);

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
  void stop() {
    if (scan != nullptr) {
      AllblueNativeLibrary.instance.bindings.discoverStop(scan);
      scan = nullptr;
    }
    messages?.close();
    if (context != nullptr) {
      calloc.free(context);
      context = nullptr;
    }
  }

  controller.onListen = () {
    try {
      final lib = AllblueNativeLibrary.instance;
      final start = lib.library.lookupFunction<
          Int32 Function(
              Uint8,
              Pointer<NativeFunction<_Complete>>,
              Pointer<Void>,
              Pointer<NativeFunction<_Detail>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverer>>),
          int Function(
              int,
              Pointer<NativeFunction<_Complete>>,
              Pointer<Void>,
              Pointer<NativeFunction<_Detail>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverer>>)>('allblue_discover_classic');
      final port = ReceivePort();
      messages = port;
      port.listen((dynamic message) {
        if (message == null) {
          stop();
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
      using((arena) {
        final out = arena<Pointer<AllblueDiscoverer>>();
        lib.checkStatus(start(
            options.includeCached ? 1 : 0,
            Native.addressOf<NativeFunction<_Complete>>(_complete),
            nullptr,
            Native.addressOf<NativeFunction<_Detail>>(_postClassic),
            context.cast(),
            out));
        scan = out.value;
      });
    } catch (error, stack) {
      stop();
      controller.addError(error, stack);
      unawaited(controller.close());
    }
  };
  controller.onCancel = stop;
  return controller.stream;
}
