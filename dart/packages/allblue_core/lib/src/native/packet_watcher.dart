import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import '../channel.dart';
import '../exception.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'native_port.dart';
import 'port_callbacks.dart';

Stream<ALLBluePacket> openPacketStream(
    Pointer<AllblueChannel> Function() channel, Set<void Function()> active) {
  late StreamController<ALLBluePacket> controller;
  ReceivePort? messages;
  NativePort? target;
  Pointer<AllblueChannel> handle = nullptr;
  ALLBlueException? terminal;

  void stop() {
    target?.close();
    target = null;
    active.remove(stop);
    // The unwatch drained native callbacks. Finish after their queued messages.
    messages?.sendPort.send(null);
    messages = null;
  }

  void onState(int state) {
    if (state != 3 || target == null) return;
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
    try {
      final lib = AllblueNativeLibrary.instance;
      final lease = NativePort(lib.library, port.sendPort);
      target = lease;
      lib.checkStatus(lease.subscriptions(handle.cast(), postPacket.cast()));
      active.add(stop);
      onState(lib.bindings.channelState(handle));
    } catch (error, stack) {
      controller.addError(error, stack);
      stop();
    }
  }

  controller = StreamController<ALLBluePacket>(onListen: start, onCancel: stop);
  return controller.stream;
}
