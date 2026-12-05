@TestOn('browser')
library;

import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:test/test.dart';

class _Port implements WebHidDeviceAdapter {
  final inputs = StreamController<HidInputReport>.broadcast();
  final frames = <(int, Uint8List)>[];
  final release = Completer<void>();
  final entered = Completer<void>();
  final features = <int>[];
  @override
  Future<void> open() async {}
  @override
  Future<void> close() => inputs.close();
  @override
  Stream<HidInputReport> get inputReports => inputs.stream;
  @override
  Future<void> sendReport(int id, Uint8List payload) async {
    frames.add((id, payload));
    if (!entered.isCompleted) entered.complete();
    await release.future;
  }

  @override
  Future<void> sendFeatureReport(int id, Uint8List data) async =>
      features.add(id);
  @override
  Future<Uint8List> receiveFeatureReport(int id) async => Uint8List(0);
}

final class _Tracked extends _Port implements WebHidTrackedOutput {
  @override
  Future<void> sendTrackedReport(
      int id, Uint8List payload, void Function() submitted) {
    final work = sendReport(id, payload);
    submitted();
    return work;
  }
}

void main() {
  for (final tracked in [true, false]) {
    test('HID cutoff with observable submission = $tracked', () async {
      final port = tracked ? _Tracked() : _Port();
      final ALLBlueHidDevice device = WebALLBlueHidDevice(port);
      addTearDown(device.close);
      final callbacks = <int>[];
      final data = Uint8List.fromList([7, 8]);
      final first =
          device.writeReport(7, data, onSubmitted: () => callbacks.add(7));
      final queued =
          device.writeReport(9, data, onSubmitted: () => callbacks.add(9));
      data[0] = 99;
      await port.entered.future;
      await device.cancelWrites();
      final a = await first, b = await queued;
      expect([
        a.outcome,
        a.confirmedBytes,
        a.submittedUnknownBytes,
        a.unsubmittedBytes
      ], [
        HidWriteOutcome.cancelled,
        0,
        tracked ? 2 : null,
        0
      ]);
      expect(b.unsubmittedBytes, 2);
      expect(port.frames, hasLength(1));
      expect(port.frames.first.$1, 7);
      expect(port.frames.first.$2, [7, 8]);
      await device.sendFeatureReport(5, Uint8List(1));
      expect(port.features, [5]);
      port.release.complete();
      final fresh = await device.writeReport(0, Uint8List(1),
          onSubmitted: () => callbacks.add(0));
      expect(fresh.outcome, HidWriteOutcome.success);
      expect(fresh.confirmedBytes, 1);
      expect(
          fresh.confirmation,
          tracked
              ? HidWriteConfirmation.osAccepted
              : HidWriteConfirmation.driverAccepted);
      expect(callbacks, tracked ? [7, 0] : <int>[]);
      await device.close();
      expect((await device.writeReport(0, Uint8List(1))).error,
          isA<ALLBlueHidDisconnectedException>());
    });
  }
}
