@TestOn('vm')
library;

import 'dart:async';
import 'dart:io';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:test/test.dart';

void main() {
  test('HID activity follows the first and last native monitor leases',
      () async {
    final states = StreamIterator(ALLBlueHidDevice.watchDiscoveryState());
    addTearDown(states.cancel);
    Future<bool> next() async {
      expect(
          await states.moveNext().timeout(const Duration(seconds: 3)), isTrue);
      return states.current;
    }

    expect(await next(), isFalse);
    await ALLBlueHidDevice.devices(filter: (_) => false);
    expect(await ALLBlueHidDevice.isDiscovering(), isFalse);
    final first = ALLBlueHidDevice.discover().listen((_) {});
    addTearDown(first.cancel);
    expect(await next(), isTrue);
    final second =
        ALLBlueHidDevice.discover(filter: (_) => false).listen((_) {});
    addTearDown(second.cancel);
    expect(await ALLBlueHidDevice.watchDiscoveryState().first, isTrue);
    await first.cancel();
    expect(await ALLBlueHidDevice.isDiscovering(), isTrue);
    await second.cancel();
    expect(await next(), isFalse);
    expect(await ALLBlueHidDevice.isDiscovering(), isFalse);
  },
      skip: !(Platform.isLinux ||
          Platform.isWindows ||
          Platform.isMacOS ||
          Platform.isAndroid));

  test('iOS reports unavailable native HID discovery', () async {
    await expectLater(ALLBlueHidDevice.isDiscovering(),
        throwsA(isA<ALLBlueHidUnsupportedException>()));
    await expectLater(ALLBlueHidDevice.watchDiscoveryState(),
        emitsError(isA<ALLBlueHidUnsupportedException>()));
  }, skip: !Platform.isIOS);
}
