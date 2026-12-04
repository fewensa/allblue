import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_serial/allblue_serial.dart';
import 'package:test/test.dart';

final class _FakeSerialPortAdapter
    implements SerialWebPortAdapter, DisconnectReasonSource {
  _FakeSerialPortAdapter({this.maxPacketSize = 32});

  @override
  final int maxPacketSize;

  final List<Uint8List> writtenChunks = <Uint8List>[];
  final StreamController<Uint8List> _readable =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();
  @override
  DisconnectReason? disconnectReason;
  bool closed = false;

  void emitChunk(Uint8List bytes) => _readable.add(bytes);

  @override
  Future<void> writeChunk(Uint8List chunk) async {
    writtenChunks.add(Uint8List.fromList(chunk));
  }

  @override
  Stream<Uint8List> get readableChunks => _readable.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    closed = true;
    await _readable.close();
    await _disconnects.close();
  }
}

final class _TrackedSerialPort extends _FakeSerialPortAdapter
    implements FrameWriteDriver {
  _TrackedSerialPort() : super(maxPacketSize: 2);

  @override
  WriteConfirmation get confirmation => WriteConfirmation.osAccepted;

  int frames = 0;
  @override
  Future<int> sendTrackedFrame(
      Uint8List bytes, void Function() submitted) async {
    submitted();
    await writeChunk(bytes);
    if (++frames == 2) {
      throw const FrameWriteFailure(1, ALLBlueIoException('partial transfer'));
    }
    return bytes.length;
  }
}

final class _FakeSerialHost implements SerialWebHostAdapter {
  _FakeSerialHost(this._ports, this._adapter);

  final List<ALLBlueDevice> _ports;
  final _FakeSerialPortAdapter _adapter;
  final StreamController<ALLBlueDevice> arrivals =
      StreamController<ALLBlueDevice>.broadcast();

  @override
  Future<List<ALLBlueDevice>> getPorts() async => _ports;

  @override
  Stream<ALLBlueDevice> watchConnections() => arrivals.stream;

  @override
  Future<SerialWebPortAdapter> openPort(SerialEndpoint endpoint) async =>
      _adapter;

  Future<void> close() => arrivals.close();
}

void main() {
  test('write reports the confirmed prefix and final frame submission',
      () async {
    final adapter = _TrackedSerialPort();
    final host = _FakeSerialHost([], adapter);
    addTearDown(host.close);
    final driver = SerialWebDriver(wasm: SerialInMemoryWasmAbi(), host: host);
    final channel = await driver.open(const SerialEndpoint(path: 'port'));
    addTearDown(channel.close);
    final events = <String>[];
    final result = await channel.writeReport(Uint8List(4),
        onSubmitted: () => events.add('submitted'));
    events.add('final');
    expect(events, ['submitted', 'final']);
    expect([
      result.outcome,
      result.confirmedBytes,
      result.submittedUnknownBytes,
      result.unsubmittedBytes
    ], [
      WriteOutcome.failure,
      3,
      1,
      0
    ]);
  });
  test(
      'device removal is visible in the first terminal event and survives close',
      () async {
    final adapter = _FakeSerialPortAdapter();
    final host = _FakeSerialHost([], adapter);
    addTearDown(host.close);
    final driver = SerialWebDriver(wasm: SerialInMemoryWasmAbi(), host: host);
    final channel = await driver.open(const SerialEndpoint(path: 'port'));
    expect(channel.disconnectReason, isNull);
    final reason = channel
        .watchState()
        .where((s) => s == ConnectionState.disconnected)
        .map((_) => channel.disconnectReason!.kind)
        .first;
    adapter.disconnectReason =
        const DisconnectReason(DisconnectKind.deviceRemoved);
    adapter._disconnects.add(null);
    expect(await reason.timeout(const Duration(seconds: 2)),
        DisconnectKind.deviceRemoved);
    await channel.close();
    expect(channel.disconnectReason!.kind, DisconnectKind.deviceRemoved);
  });
  group(
      'SerialWebDriver & SerialWasmChannel (Web Serial + 26 allblue_wasm_* exports)',
      () {
    test('supports Broadcast-Tee, chunked streaming, and WriteMode.ivtFf03',
        () async {
      final wasm = SerialInMemoryWasmAbi();
      final adapter = _FakeSerialPortAdapter(maxPacketSize: 16);
      const dev = ALLBlueDevice(
        id: 'webserial:1a86:7523:0',
        name: 'UART0',
        transport: Transport.serial,
        detail: SerialDetail(
          path: 'webserial:1a86:7523:0',
          vid: 0x1A86,
          pid: 0x7523,
        ),
      );
      final host = _FakeSerialHost(<ALLBlueDevice>[dev], adapter);
      final webDriver = SerialWebDriver(wasm: wasm, host: host);

      ALLBlue.registerRuntime(webDriver);
      try {
        final ports = await ALLBlueSerial.devices(
          filter: (d) =>
              d.detail is SerialDetail &&
              (d.detail as SerialDetail).vid == 0x1A86,
        );
        expect(ports, hasLength(1));

        final arrived = <ALLBlueDevice>[];
        final discSub = ALLBlueSerial.discover().listen(arrived.add);
        host.arrivals.add(dev);
        await Future<void>.delayed(const Duration(milliseconds: 20));
        expect(arrived, hasLength(1));
        await discSub.cancel();

        final ch = await ALLBlueSerial.open(
          SerialEndpoint(
            path: dev.id,
            baudRate: 115200,
            parity: SerialParity.none,
            stopBits: SerialStopBits.one,
            flowControl: SerialFlowControl.rtsCts,
          ),
        ) as SerialWasmChannel;
        try {
          final tap = BytesBuilder(copy: false);
          final watchSub = ch.watch().listen(tap.add);

          // Chunked UART write sliced by maxPacketSize=16.
          await ch.write(Uint8List.fromList(List<int>.generate(34, (i) => i)));
          expect(
              adapter.writtenChunks.map((c) => c.length).toList(), [16, 16, 2]);

          // Broadcast-Tee: clear Track B before readExact.
          adapter.emitChunk(Uint8List.fromList([0x01, 0x02]));
          await Future<void>.delayed(Duration.zero);
          await ch.clearReadBuffer();
          adapter.emitChunk(Uint8List.fromList([0x41, 0x43, 0x4B]));
          expect(await ch.readExact(3), Uint8List.fromList([0x41, 0x43, 0x4B]));

          await Future<void>.delayed(const Duration(milliseconds: 20));
          expect(tap.toBytes(),
              Uint8List.fromList([0x01, 0x02, 0x41, 0x43, 0x4B]));

          // IVT FF03 mode via WASM engine.
          ch.pushFlowControl(Uint8List.fromList([0x02, 8, 0]));
          ch.pushFlowControl(Uint8List.fromList([0x01, 2]));
          await ch.write(
            Uint8List.fromList(List<int>.generate(12, (i) => i)),
            mode: WriteMode.ivtFf03,
          );
          expect(
            adapter.writtenChunks.sublist(3).map((c) => c.length).toList(),
            [8, 4],
          );

          await watchSub.cancel();
        } finally {
          await ch.close();
          expect(adapter.closed, isTrue);
        }
      } finally {
        ALLBlue.registerRuntime(null);
        await host.close();
      }
    });
  });
}
