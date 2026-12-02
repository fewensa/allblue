import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../channel.dart';
import 'bindings.dart';
import 'library_loader.dart';

typedef _PacketCallback = Void Function(
    Pointer<Uint8>, Size, Pointer<Utf8>, Pointer<Utf8>, Pointer<Void>);

@Native<_PacketCallback>(
  symbol: 'allblue_dart_post_packet',
  assetId: 'package:allblue_core/packet_port',
)
external void _postPacket(Pointer<Uint8> data, int size, Pointer<Utf8> service,
    Pointer<Utf8> characteristic, Pointer<Void> context);

final class _PacketPort extends Struct {
  @Int64()
  external int port;
  external Pointer<NativeFunction<Int8 Function(Int64, Pointer<Dart_CObject>)>>
      post;
}

Stream<ALLBluePacket> openPacketStream(
    Pointer<AllblueChannel> Function() channel, Set<void Function()> active) {
  late StreamController<ALLBluePacket> controller;
  ReceivePort? messages;
  Pointer<_PacketPort> context = nullptr;
  Pointer<AllblueChannel> handle = nullptr;
  int? watchId;

  void stop() {
    final id = watchId;
    if (id != null) {
      AllblueNativeLibrary.instance.bindings.channelUnwatch(handle, id);
      watchId = null;
    }
    active.remove(stop);
    if (context != nullptr) {
      calloc.free(context);
      context = nullptr;
    }
    // The unwatch drained native callbacks. Finish after their queued messages.
    messages?.sendPort.send(null);
    messages = null;
  }

  void start() {
    handle = channel();
    if (handle == nullptr) {
      unawaited(controller.close());
      return;
    }
    final port = ReceivePort();
    messages = port;
    port.listen((dynamic message) {
      if (message == null) {
        port.close();
        unawaited(controller.close());
      } else {
        final fields = message as List<Object?>;
        controller.add(ALLBluePacket(fields[0]! as Uint8List,
            serviceUuid: fields[1] as String?,
            characteristicUuid: fields[2] as String?));
      }
    });
    final out = calloc<Uint64>();
    try {
      final lib = AllblueNativeLibrary.instance;
      final register = lib.library.lookupFunction<
          Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<NativeFunction<_PacketCallback>>,
              Pointer<Void>,
              Pointer<Uint64>),
          int Function(
              Pointer<AllblueChannel>,
              Pointer<NativeFunction<_PacketCallback>>,
              Pointer<Void>,
              Pointer<Uint64>)>('allblue_channel_watch_packets');
      context = calloc<_PacketPort>();
      context.ref
        ..port = port.sendPort.nativePort
        ..post = NativeApi.postCObject;
      lib.checkStatus(register(
          handle,
          Native.addressOf<NativeFunction<_PacketCallback>>(_postPacket),
          context.cast(),
          out));
      watchId = out.value;
      active.add(stop);
    } catch (error, stack) {
      controller.addError(error, stack);
      stop();
    } finally {
      calloc.free(out);
    }
  }

  controller = StreamController<ALLBluePacket>(onListen: start, onCancel: stop);
  return controller.stream;
}
