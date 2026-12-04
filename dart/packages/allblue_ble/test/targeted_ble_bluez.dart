import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

/// Invoke via the allblue-hwsim ble_sdk_fixture so the peer is private.
void main() {
  test('prepared characteristic writes keep the cutoff and requested property',
      () async {
    final id = Platform.environment['ALLBLUE_FIXTURE_BLE_ID']!;
    final channel = await ALLBlue.open(
        BleEndpoint(deviceId: id, profile: BleProfile.ivtFf00));
    addTearDown(channel.close);
    var submissions = 0;
    final cancelled = channel.writeCharacteristicReport(
        Uint8List.fromList([0xde]),
        characteristicUuid: 'ff02',
        withResponse: false,
        mode: WriteMode.singlePacket,
        onSubmitted: () => submissions++);
    final legacy = channel.writeCharacteristic(Uint8List.fromList([0xad]),
        characteristicUuid: 'ff02',
        withResponse: true,
        mode: WriteMode.singlePacket);
    final rejected =
        expectLater(legacy, throwsA(isA<ALLBlueCancelledException>()));
    await channel.cancelWrites();
    final stale = await cancelled;
    await rejected;
    expect([stale.outcome, stale.confirmedBytes, stale.unsubmittedBytes],
        [WriteOutcome.cancelled, 0, 1]);
    final ack = await channel.writeCharacteristicReport(Uint8List.fromList([1]),
        characteristicUuid: 'ff02',
        withResponse: true,
        mode: WriteMode.singlePacket,
        onSubmitted: () => submissions++);
    expect([ack.outcome, ack.confirmedBytes, ack.confirmation],
        [WriteOutcome.success, 1, WriteConfirmation.peerAcknowledged]);
    expect(submissions, 0);
    final command = await channel.writeCharacteristicReport(
        Uint8List.fromList([2]),
        characteristicUuid: 'ff02',
        withResponse: false,
        mode: WriteMode.singlePacket,
        onSubmitted: () => submissions++);
    expect([command.outcome, command.confirmedBytes, command.confirmation],
        [WriteOutcome.success, 1, WriteConfirmation.osAccepted]);
    expect(submissions, 1);
    expect(
        await File(Platform.environment['ALLBLUE_FIXTURE_BLE_PACKETS']!)
            .readAsLines(),
        ['01', '02']);
  });
}
