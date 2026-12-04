import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

final class _FakeBleGattAdapter implements BleWebGattFlowSupport {
  _FakeBleGattAdapter(
      {this.maxPacketSize = 20, this.hasFlowCharacteristic = true});

  @override
  final int maxPacketSize;
  @override
  final bool hasFlowCharacteristic;

  final List<Uint8List> sentFrames = <Uint8List>[];
  final StreamController<Uint8List> _sentStream =
      StreamController<Uint8List>.broadcast();
  final StreamController<Uint8List> _notifications =
      StreamController<Uint8List>.broadcast();
  final StreamController<Uint8List> _flow =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();
  bool failNextSend = false;
  bool closed = false;

  Stream<Uint8List> get onSent => _sentStream.stream;

  void emitNotification(Uint8List bytes) => _notifications.add(bytes);
  void emitFlow(Uint8List bytes) => _flow.add(bytes);
  void emitDisconnect() => _disconnects.add(null);

  @override
  Future<void> sendFrame(Uint8List frame) async {
    if (failNextSend) {
      failNextSend = false;
      throw const ALLBlueIoException('Simulated GATT write error');
    }
    final copy = Uint8List.fromList(frame);
    sentFrames.add(copy);
    _sentStream.add(copy);
  }

  @override
  Stream<Uint8List> get notifications => _notifications.stream;

  @override
  Stream<Uint8List> get flowNotifications => _flow.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    closed = true;
    await _sentStream.close();
    await _notifications.close();
    await _flow.close();
    await _disconnects.close();
  }
}

final class _GatedFrames implements FrameWriteDriver {
  final held = Completer<void>();
  final submitted = Completer<void>();
  final frames = <List<int>>[];
  @override
  WriteConfirmation get confirmation => WriteConfirmation.peerAcknowledged;
  @override
  Future<int> sendTrackedFrame(
      Uint8List bytes, void Function() onSubmit) async {
    frames.add(bytes.toList());
    onSubmit();
    if (frames.length == 2) {
      submitted.complete();
      await held.future;
    }
    return bytes.length;
  }
}

final class _FakeBleHost implements BleWebHostAdapter {
  _FakeBleHost(this._devices, this._adapter);

  final List<ALLBlueDevice> _devices;
  final _FakeBleGattAdapter _adapter;

  @override
  Future<List<ALLBlueDevice>> getDevices() async => _devices;

  @override
  Future<BleWebGattAdapter> connect(BleEndpoint endpoint) async => _adapter;
}

void main() {
  test('cancel preserves confirmed prefix, active frame and unsent suffix',
      () async {
    final tracked = _GatedFrames();
    final ch = BleWasmChannel(
        wasm: BleInMemoryWasmAbi(),
        driver: _FakeBleGattAdapter(maxPacketSize: 2),
        trackedDriver: tracked);
    addTearDown(ch.close);
    var calls = 0;
    final active = ch.writeReport(Uint8List.fromList([1, 2, 3, 4, 5]),
        onSubmitted: () => calls++);
    final queued =
        ch.writeReport(Uint8List.fromList([6]), onSubmitted: () => calls++);
    await tracked.submitted.future.timeout(const Duration(seconds: 2));
    await ch.cancelWrites();
    final a = await active, q = await queued;
    expect([
      a.outcome,
      a.confirmedBytes,
      a.submittedUnknownBytes,
      a.unsubmittedBytes
    ], [
      WriteOutcome.cancelled,
      2,
      2,
      1
    ]);
    expect([q.confirmedBytes, q.unsubmittedBytes], [0, 1]);
    expect(calls, 0);
    final fresh =
        ch.writeReport(Uint8List.fromList([7]), onSubmitted: () => calls++);
    tracked.held.complete();
    expect((await fresh).confirmation, WriteConfirmation.peerAcknowledged);
    expect(tracked.frames, [
      [1, 2],
      [3, 4],
      [7]
    ]);
    expect(calls, 1);
  });

  test('GATT disconnection publishes one cause through repeated close',
      () async {
    final adapter = _FakeBleGattAdapter();
    final driver = BleWebDriver(
        wasm: BleInMemoryWasmAbi(), host: _FakeBleHost([], adapter));
    final channel = await driver.open(const BleEndpoint(deviceId: 'peer'));
    expect(channel.disconnectReason, isNull);
    final observed = Completer<void>();
    final reasons = <DisconnectKind>[];
    channel.watchState().listen((state) {
      if (state != ConnectionState.disconnected) return;
      reasons.add(channel.disconnectReason!.kind);
      if (!observed.isCompleted) observed.complete();
    });
    adapter.emitDisconnect();
    adapter.emitDisconnect();
    await observed.future.timeout(const Duration(seconds: 3));
    await channel.close();
    expect(reasons, [DisconnectKind.bluetoothLinkLost]);
    expect(channel.disconnectReason!.kind, DisconnectKind.bluetoothLinkLost);
  });

  for (final fallback in [false, true]) {
    test('IVT stall preserves the submitted prefix, fallback=$fallback',
        () async {
      final adapter = _FakeBleGattAdapter(maxPacketSize: 2);
      final driver = BleWebDriver(
          wasm: BleInMemoryWasmAbi(), host: _FakeBleHost([], adapter));
      ALLBlue.registerRuntime(driver);
      addTearDown(() => ALLBlue.registerRuntime(null));
      final channel = await ALLBlue.open(BleEndpoint(
          deviceId: 'peer',
          profile: BleProfile.ivtFf00,
          writeMode: WriteMode.ivtFf03,
          writeStallTimeout: const Duration(milliseconds: 35),
          ivtFallbackOnCreditTimeout: fallback));
      addTearDown(channel.close);
      adapter.emitFlow(Uint8List.fromList([1, 1]));
      final write = channel.write(Uint8List.fromList([1, 2, 3, 4, 5]),
          mode: WriteMode.ivtFf03);
      if (fallback) {
        await write.timeout(const Duration(seconds: 2));
        expect(adapter.sentFrames, [
          [1, 2],
          [3, 4],
          [5]
        ]);
      } else {
        await expectLater(write, throwsA(isA<ALLBlueTimeoutException>()));
        expect(adapter.sentFrames, [
          [1, 2]
        ]);
      }
    });
  }
  test('IVT writes fall back to chunked when GATT discovery finds no FF03',
      () async {
    final adapter =
        _FakeBleGattAdapter(maxPacketSize: 2, hasFlowCharacteristic: false);
    final driver = BleWebDriver(
        wasm: BleInMemoryWasmAbi(), host: _FakeBleHost([], adapter));
    final channel = await driver.open(
        const BleEndpoint(deviceId: 'peer', writeMode: WriteMode.ivtFf03));
    try {
      await channel
          .write(Uint8List.fromList([1, 2, 3]))
          .timeout(const Duration(seconds: 1));
      expect(adapter.sentFrames, [
        [1, 2],
        [3]
      ]);
    } finally {
      await channel.close();
    }
  });

  group('BleWasmChannel (26 allblue_wasm_* exports)', () {
    test(
        'Broadcast-Tee: dual watch() + clearReadBuffer() + readExact() zero byte theft',
        () async {
      final wasm = BleInMemoryWasmAbi();
      final driver = _FakeBleGattAdapter(maxPacketSize: 20);
      final channel = BleWasmChannel(
        wasm: wasm,
        driver: driver,
        ringCapacity: 4096,
      );
      try {
        final tapA = BytesBuilder(copy: false);
        final tapB = BytesBuilder(copy: false);
        final subA = channel.watch(queueCapacity: 4096).listen(tapA.add);
        final subB = channel.watch(queueCapacity: 4096).listen(tapB.add);

        final preamble = Uint8List.fromList([1, 2, 3, 4, 5]);
        channel.pushInboundData(preamble);
        await channel.clearReadBuffer();
        expect(await channel.tryRead(maxBytes: 16), isEmpty);

        final payload =
            Uint8List.fromList(List<int>.generate(64, (i) => i + 10));
        final exactFuture = channel.readExact(
          payload.length,
          timeout: const Duration(seconds: 2),
        );
        for (var i = 0; i < payload.length; i += 16) {
          channel.pushInboundData(payload.sublist(i, i + 16));
        }

        expect(await exactFuture, payload);
        await Future<void>.delayed(const Duration(milliseconds: 20));

        final expectedAll = BytesBuilder(copy: false)
          ..add(preamble)
          ..add(payload);
        expect(tapA.toBytes(), expectedAll.toBytes());
        expect(tapB.toBytes(), expectedAll.toBytes());

        await subA.cancel();
        await subB.cancel();
      } finally {
        await channel.close();
      }
      expect(channel.state, ConnectionState.disconnected);
    });

    test('WriteMode.singlePacket & WriteMode.chunked with backpressure',
        () async {
      final wasm = BleInMemoryWasmAbi();
      final driver = _FakeBleGattAdapter(maxPacketSize: 16);
      final channel = BleWasmChannel(
        wasm: wasm,
        driver: driver,
        writeMode: WriteMode.chunked,
        overrideChunkSize: 10,
      );
      try {
        await expectLater(
          channel.write(Uint8List(17), mode: WriteMode.singlePacket),
          throwsA(isA<ALLBluePacketTooBigException>()),
        );

        channel.setWriteReady(false);
        var done = false;
        final payload = Uint8List.fromList(List<int>.generate(25, (i) => i));
        final writeFuture = channel.write(payload).then((_) => done = true);

        await Future<void>.delayed(const Duration(milliseconds: 30));
        expect(done, isFalse);

        channel.setWriteReady(true);
        await writeFuture;
        expect(done, isTrue);
        expect(driver.sentFrames.map((f) => f.length).toList(), [10, 10, 5]);
      } finally {
        await channel.close();
      }
    });

    test(
        'WriteMode.ivtFf03 enforces 0x01 credits, 0x02 LE u16 MTU & credit refund',
        () async {
      final wasm = BleInMemoryWasmAbi();
      final driver = _FakeBleGattAdapter(maxPacketSize: 64);
      final channel = BleWasmChannel(
        wasm: wasm,
        driver: driver,
        writeMode: WriteMode.ivtFf03,
      );
      try {
        // Set peer MTU = 12 (0x02, 12, 0) and grant 2 credits (0x01, 2).
        channel.pushFlowControl(Uint8List.fromList([0x02, 12, 0x00]));
        channel.pushFlowControl(Uint8List.fromList([0x01, 2]));

        // Simulate transient GATT failure on first send -> credit refunded!
        driver.failNextSend = true;
        await expectLater(
          channel.write(Uint8List(12), mode: WriteMode.ivtFf03),
          throwsA(isA<ALLBlueIoException>()),
        );

        // Both credits should still be available for a 30-byte payload (12+12+6).
        final payload = Uint8List.fromList(List<int>.generate(30, (i) => i));
        var completed = false;
        final writeFuture = channel
            .write(payload, mode: WriteMode.ivtFf03)
            .then((_) => completed = true);

        await driver.onSent.take(2).toList();
        await Future<void>.delayed(const Duration(milliseconds: 30));
        expect(completed, isFalse);

        channel.pushFlowControl(Uint8List.fromList([0x01, 1]));
        await writeFuture;
        expect(completed, isTrue);
        expect(driver.sentFrames.map((f) => f.length).toList(), [12, 12, 6]);
      } finally {
        await channel.close();
      }
    });

    test('WriteMode.customFlow = 1000 via BleWebDriver & ALLBlueBle', () async {
      final wasm = BleInMemoryWasmAbi();
      final adapter = _FakeBleGattAdapter(maxPacketSize: 100);
      const dev = ALLBlueDevice(
        id: 'web-ble-01',
        name: 'ThermalBLE',
        transport: Transport.ble,
        detail: BleDetail(rssi: -52, connectable: true),
      );
      final webDriver = BleWebDriver(
        wasm: wasm,
        host: _FakeBleHost(<ALLBlueDevice>[dev], adapter),
      );

      ALLBlue.registerRuntime(webDriver);
      try {
        final found = await ALLBlueBle.devices(
          filter: (d) => d.name == 'ThermalBLE',
        );
        expect(found, hasLength(1));

        var parsed = 0;
        final ch = await ALLBlueBle.open(
          BleEndpoint(
            deviceId: dev.id,
            profile: BleProfile.custom,
            serviceUuid: BleGattProfileUuids.nusService,
            writeUuid: BleGattProfileUuids.nusWrite,
            notifyUuid: BleGattProfileUuids.nusNotify,
            writeMode: WriteMode.customFlow,
            customFlow: CustomFlowConfig(
              initialCredits: 2,
              initialMtu: 10,
              parsePacket: (Uint8List pkt) {
                parsed++;
                if (pkt.length >= 4 && pkt[0] == 0xA5) {
                  return FlowDecision(
                    creditDelta: pkt[1],
                    newMtu: pkt[2] | (pkt[3] << 8),
                  );
                }
                return const FlowDecision();
              },
            ),
          ),
        );
        try {
          final payload = Uint8List.fromList(List<int>.generate(50, (i) => i));
          var done = false;
          final writeFuture = ch
              .write(payload, mode: WriteMode.customFlow)
              .then((_) => done = true);

          await adapter.onSent.take(2).toList();
          await Future<void>.delayed(const Duration(milliseconds: 30));
          expect(done, isFalse);

          // Vendor flow packet grants +2 credits and bumps MTU to 15 (2*10 + 2*15 = 50).
          adapter.emitFlow(Uint8List.fromList([0xA5, 2, 15, 0]));
          await writeFuture;
          expect(done, isTrue);
          expect(
            adapter.sentFrames.map((f) => f.length).toList(),
            [10, 10, 15, 15],
          );

          expect(parsed, 1);
          await ch.setCustomFlow(null);
          adapter.emitFlow(Uint8List.fromList([0xA5, 1, 15, 0]));
          await Future<void>.delayed(Duration.zero);
          expect(parsed, 1);

          // Inbound notification flows into Track B & Track A.
          final reply = Uint8List.fromList([0x4F, 0x4B]);
          adapter.emitNotification(reply);
          expect(await ch.readExact(2), reply);
        } finally {
          await ch.close();
          expect(adapter.closed, isTrue);
        }
      } finally {
        ALLBlue.registerRuntime(null);
      }
    });
  });
}
