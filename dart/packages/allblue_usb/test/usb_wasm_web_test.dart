import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_usb/allblue_usb.dart';
import 'package:test/test.dart';

final class _FakeUsbDeviceAdapter
    implements UsbWebDeviceAdapter, DisconnectReasonSource {
  _FakeUsbDeviceAdapter({this.maxPacketSize = 16});

  @override
  final int maxPacketSize;

  final List<Uint8List> sentFrames = <Uint8List>[];
  final StreamController<Uint8List> _bulkIn =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();
  @override
  DisconnectReason? disconnectReason;
  bool closed = false;

  void emitBulkIn(Uint8List bytes) => _bulkIn.add(bytes);

  @override
  Future<void> transferOut(Uint8List frame) async {
    sentFrames.add(Uint8List.fromList(frame));
  }

  @override
  Stream<Uint8List> get bulkInStream => _bulkIn.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    closed = true;
    await _bulkIn.close();
    await _disconnects.close();
  }
}

final class _TrackedUsbDevice extends _FakeUsbDeviceAdapter
    implements FrameWriteDriver {
  _TrackedUsbDevice() : super(maxPacketSize: 2);

  @override
  WriteConfirmation get confirmation => WriteConfirmation.osAccepted;

  int frames = 0;
  @override
  Future<int> sendTrackedFrame(
      Uint8List bytes, void Function() submitted) async {
    submitted();
    await transferOut(bytes);
    if (++frames == 2) {
      throw const FrameWriteFailure(1, ALLBlueIoException('partial transfer'));
    }
    return bytes.length;
  }
}

final class _FakeUsbHost implements UsbWebHostAdapter {
  _FakeUsbHost(this._devices, this._adapter);

  final List<ALLBlueDevice> _devices;
  final _FakeUsbDeviceAdapter _adapter;
  final StreamController<ALLBlueDevice> arrivals =
      StreamController<ALLBlueDevice>.broadcast();

  @override
  Future<List<ALLBlueDevice>> getDevices() async => _devices;

  @override
  Stream<ALLBlueDevice> watchConnections() => arrivals.stream;

  @override
  Future<UsbWebDeviceAdapter> openDevice(UsbEndpoint endpoint) async =>
      _adapter;

  Future<void> close() => arrivals.close();
}

void main() {
  test('write reports the confirmed prefix and final frame submission',
      () async {
    final adapter = _TrackedUsbDevice();
    final host = _FakeUsbHost([], adapter);
    addTearDown(host.close);
    final driver = UsbWebDriver(wasm: UsbInMemoryWasmAbi(), host: host);
    final channel = await driver.open(const UsbEndpoint(vid: 1, pid: 2));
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
    final adapter = _FakeUsbDeviceAdapter();
    final host = _FakeUsbHost([], adapter);
    addTearDown(host.close);
    final driver = UsbWebDriver(wasm: UsbInMemoryWasmAbi(), host: host);
    final channel = await driver.open(const UsbEndpoint(vid: 1, pid: 2));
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
  group('UsbWebDriver & UsbWasmChannel (WebUSB + 26 allblue_wasm_* exports)',
      () {
    test('supports Broadcast-Tee zero byte theft, bulk slicing & discovery',
        () async {
      final wasm = UsbInMemoryWasmAbi();
      final adapter = _FakeUsbDeviceAdapter(maxPacketSize: 16);
      const dev = ALLBlueDevice(
        id: 'webusb:fe6:811e:SN01',
        name: 'ThermalUSB',
        transport: Transport.usb,
        detail: UsbDetail(vid: 0x0FE6, pid: 0x811E, serialNumber: 'SN01'),
      );
      final host = _FakeUsbHost(<ALLBlueDevice>[dev], adapter);
      final webDriver = UsbWebDriver(wasm: wasm, host: host);

      ALLBlue.registerRuntime(webDriver);
      try {
        final found = await ALLBlueUsb.devices(
          filter: (d) =>
              d.detail is UsbDetail && (d.detail as UsbDetail).vid == 0x0FE6,
        );
        expect(found, hasLength(1));

        final discovered = <ALLBlueDevice>[];
        final discSub = ALLBlueUsb.discover().listen(discovered.add);
        host.arrivals.add(dev);
        await Future<void>.delayed(const Duration(milliseconds: 20));
        expect(discovered, hasLength(1));
        await discSub.cancel();

        final ch =
            await ALLBlueUsb.open(found.first.toEndpoint() as UsbEndpoint);
        try {
          final tap = BytesBuilder(copy: false);
          final watchSub = ch.watch().listen(tap.add);

          // Bulk OUT slicing across maxPacketSize=16.
          final outData = Uint8List.fromList(List<int>.generate(40, (i) => i));
          await ch.write(outData);
          expect(adapter.sentFrames.map((f) => f.length).toList(), [16, 16, 8]);

          // Broadcast-Tee: clear Track B without affecting Track A.
          adapter.emitBulkIn(Uint8List.fromList([0xAA, 0xBB]));
          await Future<void>.delayed(Duration.zero);
          await ch.clearReadBuffer();
          final response = Uint8List.fromList([0x10, 0x20, 0x30, 0x40]);
          adapter.emitBulkIn(response);
          expect(await ch.readExact(4), response);

          await Future<void>.delayed(const Duration(milliseconds: 20));
          expect(tap.toBytes(),
              Uint8List.fromList([0xAA, 0xBB, 0x10, 0x20, 0x30, 0x40]));

          // CustomFlow = 1000 works identically on UsbWasmChannel.
          await ch.setCustomFlow(
            CustomFlowConfig(
              initialCredits: 2,
              initialMtu: 8,
              parsePacket: (_) => const FlowDecision(creditDelta: 1),
            ),
          );
          await ch.write(
            Uint8List.fromList(List<int>.generate(12, (i) => i)),
            mode: WriteMode.customFlow,
          );
          expect(adapter.sentFrames.sublist(3).map((f) => f.length).toList(),
              [8, 4]);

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
