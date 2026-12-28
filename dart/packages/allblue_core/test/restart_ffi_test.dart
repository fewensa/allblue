@TestOn('vm')
library;

import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/src/native/bindings.dart';
import 'package:allblue_core/src/native/library_loader.dart';
import 'package:allblue_core/src/native/net_open.dart';
import 'package:allblue_core/src/native/open_control.dart';
import 'package:allblue_core/src/native/packet_watcher.dart';
import 'package:allblue_core/src/native/watcher_doorbell.dart';
import 'package:test/test.dart';

void _watch((int, SendPort) args) {
  final handle = Pointer<AllblueChannel>.fromAddress(args.$1);
  final bytes = ChannelDataWatcher(
      channel: handle, queueCapacity: 4096, onDisposed: (_) {});
  final states = ChannelStateWatcher(channel: handle, onDisposed: (_) {});
  var gotBytes = false;
  var gotPacket = false;
  states.stream.listen((_) {});
  bytes.stream.listen((_) {
    if (!gotBytes && gotPacket) args.$2.send(true);
    gotBytes = true;
  });
  openPacketStream(() => handle, {}).listen((_) {
    if (!gotPacket && gotBytes) args.$2.send(true);
    gotPacket = true;
  });
}

void _register((int, SendPort) args) {
  final handle = Pointer<AllblueChannel>.fromAddress(args.$1);
  for (var attempt = 0; attempt < 16; attempt++) {
    openPacketStream(() => handle, {}).listen((_) {});
    if (attempt == 0) args.$2.send(true);
  }
}

void main() {
  test('killed isolates release live packet, state and byte subscriptions',
      () async {
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(server.close);
    final connected = server.first;
    final address = await withNativeNet(
        TcpEndpoint(host: '127.0.0.1', port: server.port),
        nativeOpen(const NativeOpenRequest(0, false)));
    final handle = Pointer<AllblueChannel>.fromAddress(address);
    final lib = AllblueNativeLibrary.instance;
    addTearDown(() => lib.bindings.channelFree(handle));
    final socket = await connected;
    addTearDown(socket.destroy);
    final count = lib.library.lookupFunction<
        UintPtr Function(Pointer<AllblueChannel>),
        int Function(Pointer<AllblueChannel>)>('allblue_dart_watch_count');
    final producer = Timer.periodic(
        const Duration(milliseconds: 2), (_) => socket.add([1, 2, 3]));
    addTearDown(producer.cancel);
    for (var restart = 0; restart < 8; restart++) {
      final ready = ReceivePort();
      final exited = ReceivePort();
      final isolate = await Isolate.spawn(
          restart < 4 ? _watch : _register, (address, ready.sendPort),
          onExit: exited.sendPort, onError: ready.sendPort);
      try {
        expect(await ready.first.timeout(const Duration(seconds: 4)), true);
        if (restart < 4) {
          expect(count(handle), 4);
        } else {
          expect(count(handle), greaterThanOrEqualTo(2));
        }
      } finally {
        isolate.kill(priority: Isolate.immediate);
        await exited.first.timeout(const Duration(seconds: 4));
        ready.close();
        exited.close();
      }
      final timer = Stopwatch()..start();
      while (count(handle) > 0 && timer.elapsed < const Duration(seconds: 4)) {
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
      expect(count(handle), 0, reason: 'restart $restart');
    }
  });
}
