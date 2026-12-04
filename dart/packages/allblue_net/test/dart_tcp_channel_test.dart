@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_net/allblue_net_io.dart';
import 'package:test/test.dart';

const host = '127.0.0.1';
const wait = Duration(seconds: 5);

Future<(ServerSocket, Socket, Socket)> pair() async {
  final server = await ServerSocket.bind(host, 0);
  final accepted = Completer<Socket>();
  server.listen(accepted.complete);
  final client = await Socket.connect(host, server.port); // ignore: close_sinks
  return (server, client, await accepted.future.timeout(wait));
}

void main() {
  test('adopt uses the exact socket and one accept for read and watch',
      () async {
    final server = await ServerSocket.bind(host, 0);
    addTearDown(server.close);
    var accepts = 0;
    final accepted = Completer<Socket>();
    server.listen((peer) {
      accepts++;
      accepted.complete(peer);
    });
    final supplied = await Socket.connect(host, server.port);
    final channel = DartTcpChannel.adopt(supplied);
    addTearDown(channel.close);
    final peer = await accepted.future.timeout(wait);
    addTearDown(peer.destroy);
    expect(identical(channel.socket, supplied), isTrue);
    expect(accepts, 1);
    expect(channel.netInfo.localPort, peer.remotePort);
    expect(channel.netInfo.remotePort, peer.port);
    expect(channel.netInfo.localIp, peer.remoteAddress.address);
    expect(channel.netInfo.remoteIp, peer.address.address);
    expect(channel.socket.remoteAddress.address, host);
    expect(channel.socket.remotePort, server.port);
    expect(channel.socket.setOption(SocketOption.tcpNoDelay, true), isTrue);
    final tapped = channel.watch().first.timeout(wait);
    final read = channel.readExact(3, timeout: wait);
    var submitted = false;
    final report = await channel.writeReport(Uint8List.fromList([1, 2]),
        onSubmitted: () => submitted = true);
    expect(submitted, isTrue);
    expect([report.confirmation, report.confirmedBytes, report.outcome],
        [WriteConfirmation.osAccepted, 2, WriteOutcome.success]);
    expect(await peer.first.timeout(wait), [1, 2]);
    peer.add([3, 4, 5]);
    await peer.flush();
    expect(await read, [3, 4, 5]);
    expect(await tapped, [3, 4, 5]);
    expect(accepts, 1);
  });

  test('factory handles burst, EOF, sequential raw writes and repeated close',
      () async {
    final server = await ServerSocket.bind(host, 0);
    addTearDown(server.close);
    var accepts = 0;
    final accepted = Completer<Socket>();
    server.listen((peer) {
      accepts++;
      accepted.complete(peer);
    });
    final channel = await DartTcpChannel.connect(host, server.port,
        sourceAddress: host, tcpNoDelay: true);
    addTearDown(channel.close);
    final peer = await accepted.future.timeout(wait);
    addTearDown(peer.destroy);
    final states = <ConnectionState>[];
    expect(channel.disconnectReason, isNull);
    channel.watchState().listen((state) {
      states.add(state);
      if (state == ConnectionState.disconnected) {
        expect(channel.disconnectReason!.kind, DisconnectKind.peerClosed);
      }
    });
    final clientBytes = <int>[];
    final clientDone = Completer<void>();
    peer.listen(clientBytes.addAll, onDone: clientDone.complete);
    channel.socket.add([1]);
    await channel.socket.flush();
    await channel.write(Uint8List.fromList([2, 3]));
    channel.socket.add([4]);
    await channel.socket.flush();
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(clientBytes, [1, 2, 3, 4]);
    final first = channel.readExact(4, timeout: wait);
    peer.add([10]);
    peer.add([11, 12, 13]);
    await peer.flush();
    await peer.close();
    expect(await first, [10, 11, 12, 13]);
    expect(await channel.read(timeout: wait), isEmpty);
    expect(channel.state, ConnectionState.disconnected);
    expect(
        states.where((s) => s == ConnectionState.disconnected), hasLength(1));
    await channel.close();
    await channel.close();
    expect(channel.disconnectReason!.kind, DisconnectKind.peerClosed);
    await clientDone.future.timeout(wait);
    expect(accepts, 1);
    expect(() => channel.socket.setOption(SocketOption.tcpNoDelay, true),
        throwsA(isA<SocketException>()));
  });

  test('already-listened adoption leaves the socket with caller', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(supplied.destroy);
    addTearDown(peer.destroy);
    final subscription = supplied.listen((_) {});
    addTearDown(subscription.cancel);
    expect(() => DartTcpChannel.adopt(supplied), throwsStateError);
    supplied.add([6]);
    await supplied.flush();
    expect(await peer.first.timeout(wait), [6]);
  });

  test('pending reads and unsupported modes fail explicitly', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final channel = DartTcpChannel.adopt(supplied);
    addTearDown(channel.close);
    expect(await channel.tryRead(), isEmpty);
    await expectLater(channel.read(timeout: Duration.zero),
        throwsA(isA<ALLBlueTimeoutException>()));
    await expectLater(channel.write(Uint8List(1), mode: WriteMode.customFlow),
        throwsA(isA<ALLBlueUnsupportedException>()));
    await expectLater(
        channel.setCustomFlow(
            CustomFlowConfig(parsePacket: (_) => const FlowDecision())),
        throwsA(isA<ALLBlueUnsupportedException>()));
    final pending = channel.readExact(10, timeout: wait);
    await channel.close();
    await expectLater(pending, throwsA(isA<ALLBlueDisconnectedException>()));
    await expectLater(channel.write(Uint8List(1)),
        throwsA(isA<ALLBlueDisconnectedException>()));
  });

  test('raw graceful send close differs from channel destroy', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final channel = DartTcpChannel.adopt(supplied);
    addTearDown(channel.close);
    final peerDone = Completer<void>();
    peer.listen((_) {}, onDone: peerDone.complete);
    await channel.socket.close();
    await peerDone.future.timeout(wait);
    peer.add([8]);
    await peer.flush();
    expect(await channel.readExact(1, timeout: wait), [8]);
    await channel.close();
    expect(channel.state, ConnectionState.disconnected);
  });

  test('buffered bytes precede a TCP reset error', () async {
    if (!Platform.isLinux) return;
    final server = await RawServerSocket.bind(host, 0);
    addTearDown(server.close);
    final accepted = Completer<RawSocket>();
    server.listen(accepted.complete);
    final channel = await DartTcpChannel.connect(host, server.port);
    addTearDown(channel.close);
    final peer = await accepted.future.timeout(wait);
    addTearDown(peer.close);
    final firstBytes = channel.watch().first.timeout(wait);
    final streamError = Completer<Object>();
    channel.watch().listen((_) {}, onError: (Object error) {
      if (!streamError.isCompleted) streamError.complete(error);
    });
    expect(peer.write([21, 22, 23]), 3);
    expect(await firstBytes, [21, 22, 23]);
    final linger = ByteData(8)..setInt32(0, 1, Endian.host);
    peer.setRawOption(RawSocketOption(1, 13, linger.buffer.asUint8List()));
    await peer.close();
    final error = await streamError.future.timeout(wait);
    expect(channel.terminalError, same(error));
    await expectLater(
        channel.readExact(4, timeout: wait), throwsA(same(error)));
    expect(await channel.readExact(3, timeout: wait), [21, 22, 23]);
    await expectLater(channel.read(timeout: wait), throwsA(same(error)));
  });

  test('incomplete readExact leaves final EOF bytes for an ordinary read',
      () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final channel = DartTcpChannel.adopt(supplied);
    addTearDown(channel.close);
    peer.add([31, 32, 33]);
    await peer.flush();
    await peer.close();
    await expectLater(channel.readExact(4, timeout: wait),
        throwsA(isA<ALLBlueDisconnectedException>()));
    expect(await channel.read(timeout: wait), [31, 32, 33]);
    expect(await channel.read(timeout: wait), isEmpty);
  });

  test('watch-only TCP drains successive bursts and retains a bounded tail',
      () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    const capacity = 1024;
    final channel =
        DartTcpChannel.adopt(supplied, readBufferCapacity: capacity);
    addTearDown(channel.close);
    final watched =
        StreamIterator(channel.watch(queueCapacity: 65536).expand((c) => c));
    addTearDown(watched.cancel);
    for (var burst = 0; burst < 8; burst++) {
      final expected = Uint8List(capacity)..fillRange(0, capacity, burst);
      final first = watched.moveNext();
      peer.add(expected);
      await peer.flush().timeout(wait);
      expect(await first.timeout(wait), isTrue);
      expect(watched.current, burst);
      for (var i = 1; i < capacity; i++) {
        expect(await watched.moveNext().timeout(wait), isTrue);
        expect(watched.current, burst);
      }
    }
    await watched.cancel();
    expect(await channel.tryRead(maxBytes: 8192),
        Uint8List(capacity)..fillRange(0, capacity, 7));
  });

  test('small channel buffer resumes asynchronously for a larger burst',
      () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final channel = DartTcpChannel.adopt(supplied, readBufferCapacity: 1024);
    addTearDown(channel.close);
    final bytes =
        Uint8List.fromList(List.generate(2 * 1024 * 1024, (i) => i & 255));
    peer.add(bytes);
    final flushed = peer.flush();
    var eventLoopRan = false;
    Timer(const Duration(milliseconds: 5), () => eventLoopRan = true);
    await Future<void>.delayed(const Duration(milliseconds: 15));
    final received = await channel.readExact(bytes.length, timeout: wait);
    await flushed.timeout(wait);
    expect(received, bytes);
    expect(eventLoopRan, isTrue);
  });

  test('completed writes release their Zones before connection close',
      () async {
    if (!Platform.isLinux) return;
    final server = await ServerSocket.bind(host, 0);
    addTearDown(server.close);
    var accepts = 0;
    final accepted = Completer<Socket>();
    server.listen((peer) {
      accepts++;
      accepted.complete(peer);
    });
    final channel = await DartTcpChannel.connect(host, server.port);
    addTearDown(channel.close);
    final peer = await accepted.future.timeout(wait);
    addTearDown(peer.destroy);
    final received = <int>[];
    final allReceived = Completer<void>();
    peer.listen((data) {
      received.addAll(data);
      if (received.length == 256 && !allReceived.isCompleted) {
        allReceived.complete();
      }
    }, onError: allReceived.completeError);
    final activations = List<int>.filled(256, 0);
    final expected = <int>[];
    for (var i = 0; i < 128; i++) {
      final channelByte = i;
      final rawByte = 128 + i;
      expected.addAll([channelByte, rawByte]);
      await runZoned(() => channel.write(Uint8List.fromList([channelByte])),
          zoneSpecification: ZoneSpecification(run: <R>(self, parent, zone, f) {
            activations[channelByte]++;
            return parent.run(zone, f);
          }, runUnary: <R, T>(self, parent, zone, f, arg) {
            activations[channelByte]++;
            return parent.runUnary(zone, f, arg);
          }));
      await runZoned(() async {
        channel.socket.add([rawByte]);
        await channel.socket.flush();
      },
          zoneSpecification: ZoneSpecification(run: <R>(self, parent, zone, f) {
            activations[rawByte]++;
            return parent.run(zone, f);
          }, runUnary: <R, T>(self, parent, zone, f, arg) {
            activations[rawByte]++;
            return parent.runUnary(zone, f, arg);
          }));
    }
    await allReceived.future.timeout(wait);
    expect(accepts, 1);
    expect(received, expected);
    await Future<void>.delayed(Duration.zero);
    final beforeClose = List<int>.of(activations);
    await channel.close();
    await Future<void>.delayed(Duration.zero);
    final repeatedChannelZones = [
      for (var i = 0; i < 128; i++)
        if (activations[i] > beforeClose[i]) i
    ];
    final repeatedRawZones = [
      for (var i = 128; i < 256; i++)
        if (activations[i] > beforeClose[i]) i
    ];
    expect(repeatedRawZones, isEmpty);
    expect(repeatedChannelZones, isEmpty,
        reason: 'Completed write callbacks must not survive until close');
  });

  test('channel write waits for the Socket.flush future', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final gate = _FlushGateSocket(supplied); // ignore: close_sinks
    final channel = DartTcpChannel.adopt(gate);
    addTearDown(channel.close);
    var completed = false;
    final write = channel.write(Uint8List.fromList([42]));
    unawaited(write.then((_) => completed = true));
    await gate.flushStarted.future.timeout(wait);
    expect(completed, isFalse);
    gate.releaseFlush.complete();
    await write.timeout(wait);
    expect(completed, isTrue);
    expect(await peer.first.timeout(wait), [42]);
  });

  test('close interrupts a channel write waiting in Socket.flush', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final gate = _FlushGateSocket(supplied); // ignore: close_sinks
    final channel = DartTcpChannel.adopt(gate);
    addTearDown(channel.close);
    final write = channel.write(Uint8List.fromList([17]));
    await gate.flushStarted.future.timeout(wait);
    await channel.close();
    await expectLater(
        write.timeout(wait), throwsA(isA<ALLBlueDisconnectedException>()));
    gate.releaseFlush.complete();
  });

  test('close interrupts queued writes and consumes late flush error',
      () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final uncaught = <Object>[];
    await runZonedGuarded<Future<void>>(() async {
      final gate = _FlushGateSocket(supplied); // ignore: close_sinks
      final channel = DartTcpChannel.adopt(gate);
      addTearDown(channel.close);
      final first = channel.write(Uint8List.fromList([1]));
      final second = channel.write(Uint8List.fromList([2]));
      final third = channel.write(Uint8List.fromList([3]));
      final failures = [first, second, third].map((write) =>
          expectLater(write, throwsA(isA<ALLBlueDisconnectedException>())));
      await gate.flushStarted.future.timeout(wait);
      await channel.close().timeout(wait);
      await Future.wait(failures).timeout(wait);
      gate.releaseFlush.completeError(StateError('late flush error'));
      await Future<void>.delayed(Duration.zero);
    }, (error, stack) => uncaught.add(error));
    expect(uncaught, isEmpty);
  });

  test('peer EOF interrupts active and queued writes before flush settles',
      () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final gate = _FlushGateSocket(supplied); // ignore: close_sinks
    final channel = DartTcpChannel.adopt(gate);
    addTearDown(channel.close);
    final disconnected = channel
        .watchState()
        .firstWhere((state) => state == ConnectionState.disconnected)
        .timeout(wait);
    final first = channel.write(Uint8List.fromList([1]));
    final second = channel.write(Uint8List.fromList([2]));
    final failures = [first, second].map((write) =>
        expectLater(write, throwsA(isA<ALLBlueDisconnectedException>())));
    await gate.flushStarted.future.timeout(wait);
    await peer.close();
    await disconnected;
    await Future.wait(failures).timeout(wait);
    gate.releaseFlush.complete();
  });

  test('peer reset interrupts active write with original socket error',
      () async {
    if (!Platform.isLinux) return;
    final server = await RawServerSocket.bind(host, 0);
    addTearDown(server.close);
    final accepted = Completer<RawSocket>();
    server.listen(accepted.complete);
    // The adopted channel owns and closes this socket.
    // ignore: close_sinks
    final supplied = await Socket.connect(host, server.port);
    unawaited(supplied.done.catchError((Object _) {}));
    final gate = _FlushGateSocket(supplied); // ignore: close_sinks
    final channel = DartTcpChannel.adopt(gate);
    addTearDown(channel.close);
    final peer = await accepted.future.timeout(wait);
    addTearDown(peer.close);
    final disconnected = channel
        .watchState()
        .firstWhere((state) => state == ConnectionState.disconnected)
        .timeout(wait);
    final write = channel.write(Uint8List.fromList([1]));
    final failure = expectLater(write, throwsA(isA<SocketException>()));
    await gate.flushStarted.future.timeout(wait);
    final linger = ByteData(8)..setInt32(0, 1, Endian.host);
    peer.setRawOption(RawSocketOption(1, 13, linger.buffer.asUint8List()));
    await peer.close();
    await disconnected;
    await failure.timeout(wait);
    expect(channel.terminalError, isA<SocketException>());
    expect(channel.disconnectReason!.kind, DisconnectKind.transportError);
    expect(channel.disconnectReason!.message, isNotEmpty);
    gate.releaseFlush.completeError(StateError('late flush error'));
    await Future<void>.delayed(Duration.zero);
  });

  test('synchronous flush failure leaves a following write usable', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final gate = _FlushGateSocket(supplied); // ignore: close_sinks
    final channel = DartTcpChannel.adopt(gate);
    addTearDown(channel.close);
    final received = <int>[];
    final allReceived = Completer<void>();
    peer.listen((data) {
      received.addAll(data);
      if (received.length == 2 && !allReceived.isCompleted) {
        allReceived.complete();
      }
    });
    final failure = StateError('synchronous flush failure');
    gate.nextFlushError = failure;
    gate.releaseFlush.complete();
    final first = channel.write(Uint8List.fromList([1]));
    final second = channel.write(Uint8List.fromList([2]));
    await expectLater(first, throwsA(same(failure)));
    await second.timeout(wait);
    await allReceived.future.timeout(wait);
    expect(received, [1, 2]);
  });

  test('readExact timeout restores bytes; paused watch reports overflow',
      () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final channel = DartTcpChannel.adopt(supplied);
    addTearDown(channel.close);
    final watchError = Completer<Object>();
    final watcher = channel
        .watch(queueCapacity: 2)
        .listen((_) {}, onError: (Object error) => watchError.complete(error));
    watcher.pause();
    peer.add([1, 2, 3]);
    await peer.flush();
    await expectLater(
        channel.readExact(4, timeout: const Duration(milliseconds: 30)),
        throwsA(isA<ALLBlueTimeoutException>()));
    expect(await channel.readExact(3, timeout: wait), [1, 2, 3]);
    watcher.resume();
    expect(await watchError.future.timeout(wait), isA<StateError>());
    await watcher.cancel();
  });

  test('raw destroy makes the channel disconnect', () async {
    final (server, supplied, peer) = await pair();
    addTearDown(server.close);
    addTearDown(peer.destroy);
    final channel = DartTcpChannel.adopt(supplied);
    addTearDown(channel.close);
    final disconnected = channel
        .watchState()
        .firstWhere((s) => s == ConnectionState.disconnected)
        .timeout(wait);
    channel.socket.destroy();
    await disconnected;
    expect(channel.state, ConnectionState.disconnected);
    await channel.close();
    await channel.close();
  });

  test('connection failure preserves Dart SocketException', () async {
    final reserved = await ServerSocket.bind(host, 0);
    final port = reserved.port;
    await reserved.close();
    await expectLater(DartTcpChannel.connect(host, port, timeout: wait),
        throwsA(isA<SocketException>()));
  });
}

/// Test-only wrapper: the production factories return or adopt the caller's
/// real Socket. This controls only flush completion to test write ordering.
final class _FlushGateSocket implements Socket {
  _FlushGateSocket(this.inner);
  final Socket inner;
  @override
  InternetAddress get address => inner.address;
  @override
  int get port => inner.port;
  @override
  InternetAddress get remoteAddress => inner.remoteAddress;
  @override
  int get remotePort => inner.remotePort;

  final Completer<void> flushStarted = Completer<void>();
  final Completer<void> releaseFlush = Completer<void>();
  Object? nextFlushError;

  @override
  StreamSubscription<Uint8List> listen(void Function(Uint8List)? onData,
          {Function? onError, void Function()? onDone, bool? cancelOnError}) =>
      inner.listen(onData,
          onError: onError, onDone: onDone, cancelOnError: cancelOnError);
  @override
  void add(List<int> data) => inner.add(data);
  @override
  Future<void> flush() {
    final error = nextFlushError;
    if (error != null) {
      nextFlushError = null;
      throw error;
    }
    if (!flushStarted.isCompleted) flushStarted.complete();
    return releaseFlush.future.then((_) => inner.flush());
  }

  @override
  void destroy() => inner.destroy();
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
