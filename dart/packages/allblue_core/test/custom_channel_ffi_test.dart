import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  group('CustomLoopbackChannel (allblue_open_custom FFI)', () {
    test('local close publishes its stable cause before freeing the handle',
        () async {
      final ALLBlueChannel channel = await CustomLoopbackChannel.open();
      expect(channel.disconnectReason, isNull);
      final causes = channel
          .watchState()
          .where((state) => state == ConnectionState.disconnected)
          .map((_) => channel.disconnectReason!.kind)
          .toList();
      await channel.close();
      await channel.close();
      expect(await causes.timeout(const Duration(seconds: 3)),
          [DisconnectKind.localClose]);
      expect(channel.disconnectReason!.kind, DisconnectKind.localClose);
    });

    test(
        'tagged packets preserve flow ordering while both byte paths exclude control frames',
        () async {
      final channel = await CustomLoopbackChannel.open();
      addTearDown(channel.close);
      final packets = channel.watchPackets().take(2).toList();
      final bytes = channel.watch().first;
      channel.pushFlowControl(Uint8List.fromList([1, 2]));
      channel.pushData(Uint8List.fromList([3, 4, 5]));
      final frames = await packets.timeout(const Duration(seconds: 3));
      expect(
          frames.map((p) => p.kind), [PacketKind.flowControl, PacketKind.data]);
      expect(frames.map((p) => p.data), [
        [1, 2],
        [3, 4, 5]
      ]);
      expect(await bytes, [3, 4, 5]);
      expect(await channel.read(), [3, 4, 5]);
    });
    test('packet watcher preserves writes echoed from the driver isolate',
        () async {
      final ALLBlueChannel channel =
          await CustomLoopbackChannel.open(echoWrites: true);
      addTearDown(channel.close);
      final received = channel.watchPackets().take(2).toList();
      await channel.write(Uint8List.fromList([1, 2]));
      await channel.write(Uint8List.fromList([3, 4, 5]));
      final packets = await received.timeout(const Duration(seconds: 5));
      expect(packets.map((packet) => packet.data), [
        [1, 2],
        [3, 4, 5]
      ]);
      expect(
          packets.every((packet) =>
              packet.serviceUuid == null && packet.characteristicUuid == null),
          isTrue);
    });

    test('null uninstalls the FFI parser and leaves the channel usable',
        () async {
      final ch = await CustomLoopbackChannel.open();
      addTearDown(ch.close);
      var calls = 0;
      final config = CustomFlowConfig(parsePacket: (_) {
        calls++;
        return const FlowDecision(creditDelta: 1);
      });
      final frame = Uint8List.fromList([42]);
      await ch.setCustomFlow(config);
      ch.pushFlowControl(frame);
      expect(calls, 1);
      await ch.setCustomFlow(null);
      ch.pushFlowControl(frame);
      expect(calls, 1);
      await ch.setCustomFlow(config);
      ch.pushFlowControl(frame);
      expect(calls, 2);
      await ch.write(frame, mode: WriteMode.customFlow);
      expect(ch.recordedWrites.single, frame);
    });

    test('exercises all 11 channel members in echo loopback mode', () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 64,
        ringCapacity: 4096,
        writeMode: WriteMode.chunked,
        echoWrites: true,
      );
      try {
        // 1. state & 2. maxPacketSize
        expect(ch.state, ConnectionState.connected);
        expect(ch.maxPacketSize, 64);

        // 3. tryRead on empty Track B
        expect(await ch.tryRead(maxBytes: 64), isEmpty);

        // 4. watch (Track A) & 5. watchState
        final watchedBytes = <int>[];
        final watchSub =
            ch.watch(queueCapacity: 4096).listen(watchedBytes.addAll);
        final states = <ConnectionState>[];
        final stateSub = ch.watchState().listen(states.add);

        // 6. write + 7. read
        final greeting = Uint8List.fromList([1, 2, 3, 4, 5, 6]);
        await ch.write(greeting);
        final readBack = await ch.read(
          maxBytes: 64,
          timeout: const Duration(seconds: 2),
        );
        expect(readBack, greeting);

        // 8. clearReadBuffer + 9. readExact
        ch.pushData(Uint8List.fromList([0xAA, 0xBB, 0xCC]));
        await ch.clearReadBuffer();
        expect(await ch.tryRead(maxBytes: 16), isEmpty);

        final expectedExact =
            Uint8List.fromList(List<int>.generate(16, (i) => i + 10));
        final exactFuture = ch.readExact(
          expectedExact.length,
          timeout: const Duration(seconds: 2),
        );
        ch.pushData(expectedExact.sublist(0, 7));
        ch.pushData(expectedExact.sublist(7));
        expect(await exactFuture, expectedExact);

        // Allow Track A doorbell microtask to finish draining.
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(watchedBytes.length, greeting.length + 3 + expectedExact.length);

        // 10. setCustomFlow (install & replace cleanly)
        await ch.setCustomFlow(
          CustomFlowConfig(
            initialCredits: 1,
            initialMtu: 32,
            parsePacket: (_) => const FlowDecision(creditDelta: 1),
          ),
        );

        // Trigger state change event.
        ch.notifyState(ConnectionState.disconnecting);
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(states, contains(ConnectionState.disconnecting));

        await watchSub.cancel();
        await stateSub.cancel();
      } finally {
        // 11. close
        await ch.close();
      }
      expect(ch.state, ConnectionState.disconnected);
      // Idempotent second close.
      await ch.close();
    });

    test('WriteMode.singlePacket enforces maxPacketSize strictly', () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 16,
        writeMode: WriteMode.singlePacket,
      );
      try {
        final ok = Uint8List.fromList(List<int>.generate(16, (i) => i));
        await ch.write(ok, mode: WriteMode.singlePacket);
        expect(ch.recordedWrites, hasLength(1));
        expect(ch.recordedWrites.first, ok);

        final tooBig = Uint8List(17);
        await expectLater(
          ch.write(tooBig, mode: WriteMode.singlePacket),
          throwsA(isA<ALLBluePacketTooBigException>()),
        );
      } finally {
        await ch.close();
      }
    });

    test('WriteMode.chunked slices by MTU and waits on backpressure', () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 20,
        writeMode: WriteMode.chunked,
        initialWriteReady: false,
      );
      try {
        final payload = Uint8List.fromList(List<int>.generate(55, (i) => i));
        var finished = false;
        final writeFuture = ch.write(payload).then((_) => finished = true);

        await Future<void>.delayed(const Duration(milliseconds: 60));
        expect(finished, isFalse);

        // Unblock OS backpressure from main isolate while worker is waiting.
        ch.setWriteReady(true);
        await writeFuture.timeout(const Duration(seconds: 3));
        expect(finished, isTrue);

        expect(ch.recordedWrites.map((p) => p.length).toList(), [20, 20, 15]);
        final reassembled = BytesBuilder(copy: false);
        for (final pkt in ch.recordedWrites) {
          reassembled.add(pkt);
        }
        expect(reassembled.toBytes(), payload);
      } finally {
        await ch.close();
      }
    });

    test('WriteMode.ivtFf03 enforces credit (0x01) and LE u16 MTU (0x02)',
        () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 64,
        writeMode: WriteMode.ivtFf03,
      );
      try {
        // Set peer MTU = 12 (0x02, 12, 0) and grant 2 credits (0x01, 2).
        ch.pushFlowControl(Uint8List.fromList([0x02, 12, 0x00]));
        ch.pushFlowControl(Uint8List.fromList([0x01, 2]));

        final payload = Uint8List.fromList(List<int>.generate(30, (i) => i));
        var completed = false;
        final writeFuture = ch
            .write(payload, mode: WriteMode.ivtFf03)
            .then((_) => completed = true);

        // Wait until first 2 packets (24 bytes) are sent; 3rd packet waits for credit.
        await ch.writtenPackets
            .take(2)
            .toList()
            .timeout(const Duration(seconds: 3));
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(completed, isFalse);

        // Grant final credit to finish the remaining 6 bytes.
        ch.pushFlowControl(Uint8List.fromList([0x01, 1]));
        await writeFuture.timeout(const Duration(seconds: 3));
        expect(completed, isTrue);

        expect(ch.recordedWrites.map((p) => p.length).toList(), [12, 12, 6]);
      } finally {
        await ch.close();
      }
    });

    test('WriteMode.customFlow (1000) updates credits & MTU without deadlock',
        () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 100,
        writeMode: WriteMode.customFlow,
      );
      try {
        final parsedFrames = <Uint8List>[];
        await ch.setCustomFlow(
          CustomFlowConfig(
            initialCredits: 2,
            initialMtu: 10,
            parsePacket: (Uint8List packet) {
              parsedFrames.add(packet);
              // Vendor header: [0xA5, creditDelta, mtuLo, mtuHi]
              if (packet.length >= 4 && packet[0] == 0xA5) {
                final credits = packet[1];
                final mtu = packet[2] | (packet[3] << 8);
                return FlowDecision(creditDelta: credits, newMtu: mtu);
              }
              return const FlowDecision();
            },
          ),
        );

        final payload = Uint8List.fromList(List<int>.generate(50, (i) => i));
        var done = false;
        final writeFuture = ch
            .write(payload, mode: WriteMode.customFlow)
            .then((_) => done = true);

        // First 2 packets use initialCredits=2, initialMtu=10 -> 20 bytes sent.
        await ch.writtenPackets
            .take(2)
            .toList()
            .timeout(const Duration(seconds: 3));
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(done, isFalse);

        // Push custom flow frame: +2 credits, update MTU to 15 (remaining 30 bytes = 2x15).
        ch.pushFlowControl(Uint8List.fromList([0xA5, 2, 15, 0]));
        await writeFuture.timeout(const Duration(seconds: 3));
        expect(done, isTrue);

        expect(parsedFrames, hasLength(1));
        expect(
            ch.recordedWrites.map((p) => p.length).toList(), [10, 10, 15, 15]);

        // Replace custom flow parser live and verify old callable drains safely.
        await ch.setCustomFlow(
          CustomFlowConfig(
            initialCredits: 1,
            initialMtu: 20,
            parsePacket: (_) => const FlowDecision(creditDelta: 1),
          ),
        );
        await ch.write(Uint8List.fromList([1, 2, 3]),
            mode: WriteMode.customFlow);
        expect(ch.recordedWrites.last, Uint8List.fromList([1, 2, 3]));
      } finally {
        await ch.close();
      }
    });

    test(
        'Broadcast-Tee: dual watch() listeners + clearReadBuffer() + readExact() zero byte theft',
        () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 64,
        ringCapacity: 65536,
      );
      try {
        final tapA = BytesBuilder(copy: false);
        final tapB = BytesBuilder(copy: false);
        const preambleCount = 40;
        const chunkLen = 17;
        const postClearCount = 160;
        const totalBytes = (preambleCount + postClearCount) * chunkLen;

        final tapADone = Completer<void>();
        final tapBDone = Completer<void>();

        final subA = ch.watch(queueCapacity: 65536).listen((chunk) {
          tapA.add(chunk);
          if (tapA.length >= totalBytes && !tapADone.isCompleted) {
            tapADone.complete();
          }
        });
        final subB = ch.watch(queueCapacity: 65536).listen((chunk) {
          tapB.add(chunk);
          if (tapB.length >= totalBytes && !tapBDone.isCompleted) {
            tapBDone.complete();
          }
        });

        final expectedAll = BytesBuilder(copy: false);
        final expectedPostClear = BytesBuilder(copy: false);

        // Push preamble traffic before clearing Track B.
        for (var i = 0; i < preambleCount; i++) {
          final frame = Uint8List.fromList(
            List<int>.generate(chunkLen, (j) => (i * chunkLen + j) & 0xFF),
          );
          expectedAll.add(frame);
          ch.pushData(frame);
        }

        // Clearing Track B must NOT drop anything from Track A watchers.
        await ch.clearReadBuffer();

        // Start Track B readExact concurrently with remaining pushes.
        final readFuture = ch.readExact(
          postClearCount * chunkLen,
          timeout: const Duration(seconds: 5),
        );

        for (var i = 0; i < postClearCount; i++) {
          final frame = Uint8List.fromList(
            List<int>.generate(
              chunkLen,
              (j) => ((preambleCount + i) * chunkLen + j) & 0xFF,
            ),
          );
          expectedAll.add(frame);
          expectedPostClear.add(frame);
          ch.pushData(frame);
        }

        final trackBBytes = await readFuture;
        await Future.wait<void>([
          tapADone.future.timeout(const Duration(seconds: 5)),
          tapBDone.future.timeout(const Duration(seconds: 5)),
        ]);

        expect(trackBBytes, expectedPostClear.toBytes());
        expect(tapA.toBytes(), expectedAll.toBytes());
        expect(tapB.toBytes(), expectedAll.toBytes());

        await subA.cancel();
        await subB.cancel();
      } finally {
        await ch.close();
      }
    });

    test('rapid open/watch/write/close stress cycle leaks zero resources',
        () async {
      for (var i = 0; i < 30; i++) {
        final ch = await CustomLoopbackChannel.open(
          maxPacketSize: 32,
          echoWrites: true,
        );
        final sub = ch.watch().listen((_) {});
        await ch.write(Uint8List.fromList([i & 0xFF, 0x42]));
        final echoed =
            await ch.readExact(2, timeout: const Duration(seconds: 2));
        expect(echoed, Uint8List.fromList([i & 0xFF, 0x42]));
        await sub.cancel();
        await ch.close();
      }
    });
  });

  group('ALLBlue native discovery (devices & discover)', () {
    test('ALLBlue.devices and ALLBlue.discover open and cancel cleanly',
        () async {
      final serialDevices = await ALLBlue.devices(
        transport: Transport.serial,
        filter: (d) => d.transport == Transport.serial,
      );
      expect(serialDevices, isA<List<ALLBlueDevice>>());

      final sub = ALLBlue.discover(
        transport: Transport.serial,
        filter: (d) => d.detail is SerialDetail,
      ).listen((_) {});
      await Future<void>.delayed(const Duration(milliseconds: 50));
      await sub.cancel();
    });
  });
}
