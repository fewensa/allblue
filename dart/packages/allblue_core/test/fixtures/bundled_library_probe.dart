import 'dart:async';
import 'dart:ffi';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/src/native/classic_discovery.dart';
import 'package:allblue_core/src/native/library_loader.dart';
import 'package:allblue_core/src/native/port_callbacks.dart';
import 'package:allblue_core/src/native/watcher_doorbell.dart';

Future<void> main() async {
  final core = AllblueNativeLibrary.instance;
  if (core.versionString() != 'bundled core fixture') {
    throw StateError('Expected the packaged liballblue.so');
  }
  final expected = {Transport.ble, Transport.net};
  final transports = ALLBlue.supportedTransports;
  if (transports.length != expected.length ||
      !transports.containsAll(expected)) {
    throw StateError('Unexpected supported transports: $transports');
  }

  final callbacks = {
    'allblue_dart_post_packet': postPacket.address,
    'allblue_dart_post_submitted': postSubmitted.address,
    'allblue_dart_post_net': postNet.address,
    'allblue_dart_complete_net': completeNet.address,
    'allblue_dart_post_classic': postClassic.address,
    'allblue_dart_complete_classic': completeClassic.address,
  };
  for (final entry in callbacks.entries) {
    if (core.library.lookup<Void>(entry.key).address != entry.value) {
      throw StateError('${entry.key} did not resolve from liballblue.so');
    }
  }

  for (final (interactive, expected) in [
    (false, 'passive'),
    (true, 'interactive')
  ]) {
    final device = await openDiscoveryStream(
      transport: Transport.ble,
      interactive: interactive,
    ).first;
    if (device.id != expected) {
      throw StateError('Expected $expected BLE startup, got ${device.id}');
    }
  }

  final lib = core.library;
  final prepareClassic = lib.lookupFunction<Void Function(), void Function()>(
    'allblue_fixture_prepare_classic',
  );
  final entered = lib.lookupFunction<Int32 Function(), int Function()>(
    'allblue_fixture_classic_entered',
  );
  final releaseClassic = lib.lookupFunction<Void Function(), void Function()>(
    'allblue_fixture_release_classic',
  );
  final stops = lib.lookupFunction<Int32 Function(), int Function()>(
    'allblue_fixture_classic_stops',
  );

  Future<void> waitForClassic() async {
    final timer = Stopwatch()..start();
    while (entered() == 0) {
      if (timer.elapsed > const Duration(seconds: 5)) {
        throw StateError(
            'Classic discovery never entered the native start call');
      }
      await Future<void>.delayed(const Duration(milliseconds: 1));
    }
  }

  prepareClassic();
  final result = discoverClassic(const ClassicDiscoveryOptions()).toList();
  await waitForClassic();
  releaseClassic();
  if ((await result).single.id != 'classic' || stops() != 1) {
    throw StateError('Classic discovery did not deliver a result and close');
  }

  prepareClassic();
  final subscription = discoverClassic(const ClassicDiscoveryOptions()).listen(
    (_) => throw StateError('Received a result after cancellation'),
  );
  await waitForClassic();
  final cancellation = subscription.cancel();
  releaseClassic();
  await cancellation;
  if (stops() != 2) {
    throw StateError('Cancelled Classic startup leaked its handle');
  }
}
