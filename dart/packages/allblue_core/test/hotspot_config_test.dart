import 'dart:ffi';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/src/native/net_open.dart';
import 'package:ffi/ffi.dart';
import 'package:test/test.dart';

void main() {
  test('native hotspot options retain the SSID match and ownership', () {
    using((arena) {
      for (final ssid in const [
        SsidMatch.exact('Printer'),
        SsidMatch.prefix('Print'),
      ]) {
        for (final once in [true, false]) {
          final config = WifiHotspotConfig(ssid: ssid, joinOnce: once);
          final options = nativeWifi(arena, config).ref;
          expect(options.ssid.toDartString(), ssid.value);
          expect(options.matchPrefix, ssid.isPrefix ? 1 : 0);
          expect(options.persistent, once ? 0 : 1);
        }
      }
    });
  });
}
