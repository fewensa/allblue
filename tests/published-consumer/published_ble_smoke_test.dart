import 'dart:io';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  testWidgets('published native assets exchange GATT data with BlueZ', (
    tester,
  ) async {
    await tester.runAsync(() async {
      expect(await ALLBlueBle.adapterState(), BleAdapterState.on);
      final channel = await ALLBlue.open(
        BleEndpoint(
          deviceId: Platform.environment['ALLBLUE_FIXTURE_BLE_ID']!,
          profile: BleProfile.ivtFf00,
          writeMode: WriteMode.ivtFf03,
          overrideChunkSize: 2,
        ),
      );
      try {
        final ble = channel as BleChannel;
        expect(await ble.readCharacteristic('ff04', serviceUuid: 'ff00'), [
          1,
          2,
          3,
        ]);
        expect((await ble.mtu()).effectivePayload, 2);
        await channel.write(Uint8List.fromList([0x41, 0x42]));
        final packetLog = File(
          Platform.environment['ALLBLUE_FIXTURE_BLE_PACKETS']!,
        );
        expect(await packetLog.readAsLines(), contains('4142'));
      } finally {
        await channel.close();
      }
    });
  });
}
