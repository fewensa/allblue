import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:test/test.dart';

final class _FakeWebHidDeviceAdapter implements WebHidDeviceAdapter {
  final StreamController<HidInputReport> _inputs =
      StreamController<HidInputReport>.broadcast();
  final List<(int reportId, Uint8List payload)> sentOutputs =
      <(int, Uint8List)>[];
  final Map<int, Uint8List> rawFeatures = <int, Uint8List>{};
  bool opened = false;
  bool closed = false;

  void pushInput(int reportId, Uint8List payload) {
    _inputs.add(HidInputReport(reportId: reportId, data: payload));
  }

  @override
  Future<void> open() async {
    opened = true;
  }

  @override
  Future<void> sendReport(int reportId, Uint8List payload) async {
    sentOutputs.add((reportId, Uint8List.fromList(payload)));
  }

  @override
  Future<void> sendFeatureReport(int reportId, Uint8List payload) async {
    // Emulate WebHID receiveFeatureReport framing:
    // reportId == 0 -> raw payload without prefix;
    // reportId in 1..255 -> leading reportId byte + payload.
    rawFeatures[reportId] = encodePrefixedHidReport(reportId, payload);
  }

  @override
  Future<Uint8List> receiveFeatureReport(int reportId) async {
    final raw = rawFeatures[reportId];
    if (raw == null) {
      throw ALLBlueHidNotFoundException('No feature report for ID $reportId');
    }
    return Uint8List.fromList(raw);
  }

  @override
  Stream<HidInputReport> get inputReports => _inputs.stream;

  @override
  Future<void> close() async {
    closed = true;
    await _inputs.close();
  }
}

final class _FakeWebHidHost implements WebHidHostAdapter {
  _FakeWebHidHost(this._infos, this._adapters);

  final List<ALLBlueHidInfo> _infos;
  final Map<String, _FakeWebHidDeviceAdapter> _adapters;
  final StreamController<ALLBlueHidInfo> arrivals =
      StreamController<ALLBlueHidInfo>.broadcast();

  @override
  Future<List<ALLBlueHidInfo>> getDevices() async => _infos;

  @override
  Stream<ALLBlueHidInfo> watchConnections() => arrivals.stream;

  @override
  Future<WebHidDeviceAdapter> openAdapter(String deviceIdOrPath) async {
    final adapter = _adapters[deviceIdOrPath];
    if (adapter == null) {
      throw ALLBlueHidNotFoundException('Unknown HID device: $deviceIdOrPath');
    }
    return adapter;
  }

  Future<void> close() => arrivals.close();
}

void main() {
  group('Standalone allblue_hid dependency hygiene', () {
    test('pubspec.yaml has zero dependency on allblue_core', () {
      final pubspec = File('packages/allblue_hid/pubspec.yaml').existsSync()
          ? File('packages/allblue_hid/pubspec.yaml')
          : File('pubspec.yaml');
      final text = pubspec.readAsStringSync();
      expect(text, contains('name: allblue_hid'));
      expect(text, isNot(contains('allblue_core')));
      expect(text, contains('ffi:'));
      expect(text, contains('meta:'));
      expect(text, contains('hooks:'));
      expect(text, contains('code_assets:'));
    });
  });

  group('Native liballblue_hid FFI loopback (allblue_hid_open_custom)', () {
    test('prepared output preserves the admitted cutoff and report selector',
        () async {
      final dev = await CustomHidLoopbackDevice.open();
      addTearDown(dev.close);
      var submitted = 0;
      final writes = List.generate(
          2,
          (i) =>
              dev.writeReport(i, Uint8List(4), onSubmitted: () => submitted++));
      await dev.cancelWrites();
      final reports = await Future.wait(writes);
      for (final r in reports) {
        expect([r.outcome, r.confirmedBytes, r.unsubmittedBytes],
            [HidWriteOutcome.cancelled, 0, 4]);
        expect(r.confirmation, HidWriteConfirmation.driverAccepted);
        expect(r.observesSubmission, isFalse);
      }
      final fresh = await dev.writeReport(42, Uint8List.fromList([42, 9]),
          onSubmitted: () => submitted++);
      expect(fresh.outcome, HidWriteOutcome.success);
      expect(fresh.confirmedBytes, 2);
      expect(dev.recordedOutputs.last.$1, 42);
      expect(dev.recordedOutputs.last.$2, [42, 9]);
      expect(submitted, 0);
    });

    test(
        'enforces Report ID 0 (unnumbered) vs Report ID 2 (numbered) across '
        'output, input, feature, and Broadcast-Tee watchInputReports',
        () async {
      final dev = await CustomHidLoopbackDevice.open(echoOutputToInput: false);
      try {
        // Attach two independent Track A watchers.
        final watchA = <HidInputReport>[];
        final watchB = <HidInputReport>[];
        final subA = dev.watchInputReports().listen(watchA.add);
        final subB = dev.watchInputReports().listen(watchB.add);

        // 1. Report ID 0 (unnumbered) output & feature reports.
        final out0 = Uint8List.fromList([0x10, 0x20, 0x30]);
        expect(await dev.writeOutputReport(0, out0), out0.length);

        final feat0 = Uint8List.fromList([0xAA, 0xBB]);
        await dev.sendFeatureReport(0, feat0);
        expect(await dev.getFeatureReport(0, maxLength: 16), feat0);

        // 2. Report ID 2 (numbered 1..255) output & feature reports.
        final out2 = Uint8List.fromList([0x04, 0x00, 0xFF]);
        expect(await dev.writeOutputReport(2, out2), out2.length);

        final feat2 = Uint8List.fromList([0x11, 0x22, 0x33, 0x44]);
        await dev.sendFeatureReport(2, feat2);
        expect(await dev.getFeatureReport(2, maxLength: 16), feat2);

        expect(dev.recordedOutputs, hasLength(2));
        expect(dev.recordedOutputs[0].$1, 0);
        expect(dev.recordedOutputs[0].$2, out0);
        expect(dev.recordedOutputs[1].$1, 2);
        expect(dev.recordedOutputs[1].$2, out2);

        // 3. Push preamble report, clear Track B, then push ID 0 and ID 2 inputs.
        dev.pushInputReport(0, Uint8List.fromList([0xDE, 0xAD]));
        await Future<void>.delayed(const Duration(milliseconds: 30));
        await dev.clearReadBuffer();

        final in0 = Uint8List.fromList([0x01, 0x02, 0x03]);
        final in2 = Uint8List.fromList([0x09, 0x08, 0x07, 0x06]);
        dev.pushInputReport(0, in0);
        dev.pushInputReport(2, in2);

        final (rId0, rData0) = await dev.readInputReport(
          maxBytes: 64,
          timeout: const Duration(seconds: 2),
        );
        expect(rId0, 0);
        expect(rData0, in0);

        final (rId2, rData2) = await dev.readInputReport(
          maxBytes: 64,
          timeout: const Duration(seconds: 2),
        );
        expect(rId2, 2);
        expect(rData2, in2);

        // Allow doorbell microtasks to finish delivering all 3 reports to Track A.
        await Future<void>.delayed(const Duration(milliseconds: 50));
        expect(watchA.map((r) => r.reportId).toList(), [0, 0, 2]);
        expect(watchA[0].data, Uint8List.fromList([0xDE, 0xAD]));
        expect(watchA[1].data, in0);
        expect(watchA[2].data, in2);
        expect(watchB.map((r) => r.reportId).toList(), [0, 0, 2]);

        // Out-of-range report ID must reject cleanly before hitting FFI.
        expect(
          () => dev.writeOutputReport(256, Uint8List(1)),
          throwsA(isA<ALLBlueHidInvalidArgException>()),
        );

        await subA.cancel();
        await subB.cancel();
      } finally {
        await dev.close();
      }
      // Idempotent close.
      await dev.close();
    });

    test('native ALLBlueHidDevice.devices and discover open and cancel cleanly',
        () async {
      final list = await ALLBlueHidDevice.devices(
        filter: (info) => info.vid == 0xFFFF && info.pid == 0xFFFF,
      );
      expect(list, isEmpty);

      final sub = ALLBlueHidDevice.discover(
        filter: (info) => info.usagePage == 0xFF00,
      ).listen((_) {});
      await Future<void>.delayed(const Duration(milliseconds: 40));
      await sub.cancel();
    });
  });

  group('WebHID driver (navigator.hid framing & Broadcast-Tee)', () {
    test('enforces identical Report ID 0 vs 2 framing and Broadcast-Tee',
        () async {
      final adapter = _FakeWebHidDeviceAdapter();
      const info = ALLBlueHidInfo(
        id: 'webhid:5e0:1200:ff00:1:0',
        path: 'webhid:5e0:1200:ff00:1:0',
        vid: 0x05E0,
        pid: 0x1200,
        usagePage: 0xFF00,
        usage: 0x01,
        busType: HidBusType.usb,
        product: 'Scanner',
      );
      final host = _FakeWebHidHost(<ALLBlueHidInfo>[info], {info.id: adapter});
      ALLBlueHidDevice.registerRuntime(WebALLBlueHidRuntime(host));

      try {
        final found = await ALLBlueHidDevice.devices(
          filter: (d) => d.vid == 0x05E0 && d.usagePage == 0xFF00,
        );
        expect(found, hasLength(1));

        final arrived = <ALLBlueHidInfo>[];
        final discSub = ALLBlueHidDevice.discover(
          filter: (d) => d.vid == 0x05E0,
        ).listen(arrived.add);
        host.arrivals.add(info);
        await Future<void>.delayed(const Duration(milliseconds: 20));
        expect(arrived, hasLength(1));
        await discSub.cancel();

        final hid = await ALLBlueHidDevice.open(found.first);
        try {
          expect(adapter.opened, isTrue);

          final tapped = <HidInputReport>[];
          final watchSub = hid.watchInputReports().listen(tapped.add);

          // Report ID 0 (unnumbered): no prefix byte in raw feature buffer.
          final f0 = Uint8List.fromList([0x55, 0x66]);
          await hid.sendFeatureReport(0, f0);
          expect(adapter.rawFeatures[0], f0);
          expect(await hid.getFeatureReport(0, maxLength: 16), f0);

          // Report ID 2 (numbered): raw WebHID DataView carries leading 0x02,
          // normalized getFeatureReport strips 0x02 to match native FFI.
          final f2 = Uint8List.fromList([0x77, 0x88, 0x99]);
          await hid.sendFeatureReport(2, f2);
          expect(adapter.rawFeatures[2],
              Uint8List.fromList([0x02, 0x77, 0x88, 0x99]));
          expect(await hid.getFeatureReport(2, maxLength: 16), f2);

          // Output reports pass separated (reportId, payload).
          expect(
            await hid.writeOutputReport(0, Uint8List.fromList([1, 2])),
            2,
          );
          expect(
            await hid.writeOutputReport(2, Uint8List.fromList([3, 4, 5])),
            3,
          );
          expect(adapter.sentOutputs[0].$1, 0);
          expect(adapter.sentOutputs[0].$2, Uint8List.fromList([1, 2]));
          expect(adapter.sentOutputs[1].$1, 2);
          expect(adapter.sentOutputs[1].$2, Uint8List.fromList([3, 4, 5]));

          // Short buffer leaves report queued for retry.
          adapter.pushInput(2, Uint8List.fromList([10, 20, 30, 40]));
          await expectLater(
            hid.readInputReport(
              maxBytes: 2,
              timeout: const Duration(milliseconds: 200),
            ),
            throwsA(isA<ALLBlueHidPacketTooBigException>()),
          );
          final (id, payload) = await hid.readInputReport(
            maxBytes: 16,
            timeout: const Duration(milliseconds: 200),
          );
          expect(id, 2);
          expect(payload, Uint8List.fromList([10, 20, 30, 40]));

          // Clear Track B while Track A watcher receives everything.
          adapter.pushInput(0, Uint8List.fromList([0xFA]));
          await Future<void>.delayed(Duration.zero);
          await hid.clearReadBuffer();
          adapter.pushInput(0, Uint8List.fromList([0xFB]));
          final (id0, p0) = await hid.readInputReport(
            maxBytes: 16,
            timeout: const Duration(milliseconds: 200),
          );
          expect(id0, 0);
          expect(p0, Uint8List.fromList([0xFB]));

          await Future<void>.delayed(const Duration(milliseconds: 20));
          expect(tapped.map((r) => r.reportId).toList(), [2, 0, 0]);
          await watchSub.cancel();
        } finally {
          await hid.close();
          expect(adapter.closed, isTrue);
        }
      } finally {
        ALLBlueHidDevice.registerRuntime(null);
        await host.close();
      }
    });
  });
}
