@TestOn('vm')
library;

import 'dart:io';
import 'dart:async';
import 'dart:typed_data';
import 'package:allblue_classic/allblue_classic.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  test('picker and observation report their separate host boundaries',
      () async {
    if (Platform.environment.containsKey('ALLBLUE_MFI_FIXTURE')) return;
    if (!Platform.isIOS) {
      await expectLater(ALLBlueClassic.showAccessoryPicker(),
          throwsA(isA<ALLBlueUnsupportedException>()));
    }
    if (!Platform.isMacOS && !Platform.isIOS) {
      await expectLater(ALLBlueClassic.watchAccessories(),
          emitsError(isA<ALLBlueUnsupportedException>()));
    }
  });
  test(
      'fixture preserves picker cancellation, selected protocol and observation cleanup',
      () async {
    final events = StreamIterator(ALLBlueClassic.watchAccessories());
    try {
      expect(await events.moveNext(), isTrue);
      final attached = events.current;
      expect(attached.attached, isTrue);
      await expectLater(ALLBlueClassic.showAccessoryPicker(),
          throwsA(isA<ALLBlueCancelledException>()));
      await ALLBlueClassic.showAccessoryPicker();
      final selected = (await ALLBlueClassic.devices())
          .singleWhere((d) => d.id == attached.device.id);
      final protocol = (selected.detail as ClassicDetail).mfiProtocols.single;
      final channel = await ALLBlueClassic.open(
          ClassicEndpoint(deviceId: selected.id, mfiProtocol: protocol));
      try {
        await channel.write(Uint8List.fromList([0x41]));
        expect(await channel.readExact(1), [0x41]);
      } finally {
        await channel.close();
      }
      expect(await events.moveNext(), isTrue);
      expect(events.current.attached, isFalse);
      expect(events.current.device.id, selected.id);
    } finally {
      await events.cancel();
    }
    expect((await ALLBlueClassic.watchAccessories().first).attached, isTrue);
  }, skip: !Platform.environment.containsKey('ALLBLUE_MFI_FIXTURE'));
}
