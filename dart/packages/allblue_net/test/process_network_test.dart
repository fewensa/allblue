@TestOn('vm')
library;

import 'dart:io';

import 'package:allblue_core/allblue_core.dart'
    show ALLBlueInvalidArgException, ALLBlueUnsupportedException;
import 'package:allblue_net/allblue_net.dart';
import 'package:test/test.dart';

void main() {
  const wifi = WifiHotspotConfig(ssid: SsidMatch.exact('Printer'));
  const binding = NetworkBinding(networkHandle: 42);

  test('process routing requires exactly one target', () async {
    await expectLater(ProcessNetworkBinding.acquire(),
        throwsA(isA<ALLBlueInvalidArgException>()));
    await expectLater(
        ProcessNetworkBinding.acquire(wifi: wifi, binding: binding),
        throwsA(isA<ALLBlueInvalidArgException>()));
  });

  test('desktop hosts report process routing as unsupported', () async {
    await expectLater(
        ProcessNetworkBinding.acquire(wifi: wifi, interactive: true),
        throwsA(isA<ALLBlueUnsupportedException>()));
    await expectLater(ProcessNetworkBinding.acquire(binding: binding),
        throwsA(isA<ALLBlueUnsupportedException>()));
  }, skip: Platform.isAndroid);
}
