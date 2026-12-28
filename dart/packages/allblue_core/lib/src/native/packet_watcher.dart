import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../channel.dart';
import '../exception.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'native_port.dart';
import 'port_callbacks.dart';

typedef _PacketCallback = Void Function(Pointer<Void>, Pointer<Void>);

Stream<ALLBluePacket> openPacketStream(
    Pointer<AllblueChannel> Function() channel, Set<void Function()> active) {
  late StreamController<ALLBluePacket> controller;
  ReceivePort? messages;
  NativePort? target;
  Pointer<AllblueChannel> handle = nullptr;
  int? watchId;
  ALLBlueException? terminal;

  void stop() {
    watchId = null;
    target?.close();
    target = null;
    active.remove(stop);
    // The unwatch drained native callbacks. Finish after their queued messages.
    messages?.sendPort.send(null);
    messages = null;
  }

  void onState(int state) {
    if (state != 3 || watchId == null) return;
    final lib = AllblueNativeLibrary.instance;
    final status = lib.library.lookupFunction<
        Int32 Function(Pointer<AllblueChannel>),
        int Function(
            Pointer<AllblueChannel>)>('allblue_channel_terminal_error')(handle);
    if (status != 0) {
      terminal = ALLBlueException.fromStatus(status, lib.lastErrorMessage());
    }
    stop();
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
      if (message is int) {
        onState(message);
      } else if (message == null) {
        if (terminal != null) controller.addError(terminal!);
        port.close();
        unawaited(controller.close());
      } else {
        final fields = message as List<Object?>;
        controller.add(ALLBluePacket(fields[0]! as Uint8List,
            serviceUuid: fields[1] as String?,
            characteristicUuid: fields[2] as String?,
            kind: PacketKind.values[fields[3]! as int],
            remoteIp: fields[4] as String?,
            remotePort: fields[4] == null ? null : fields[5] as int?,
            source: fields[6] as String?));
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
              Pointer<Uint64>)>('allblue_channel_watch_packet_details');
      final lease = NativePort(lib.library, port.sendPort);
      target = lease;
      final state = lib.library.lookup<NativeFunction<AllblueWatchStateNative>>(
          'allblue_dart_state');
      lib.checkStatus(register(handle, postPacket, lease.context, out));
      watchId = out.value;
      active.add(stop);
      try {
        lib.checkStatus(
            lib.bindings.channelWatchState(handle, state, lease.context, out));
      } catch (_) {
        lib.bindings.channelUnwatch(handle, watchId!);
        rethrow;
      }
      lease.subscriptions(handle.cast(), out.value, watchId!);
      onState(lib.bindings.channelState(handle));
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
