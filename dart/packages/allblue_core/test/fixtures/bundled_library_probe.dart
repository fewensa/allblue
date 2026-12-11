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

  final lib = core.library;
  final prepareClassic = lib.lookupFunction<Void Function(), void Function()>(
    'allblue_fixture_prepare_classic',
  );
  final classicEntered = lib.lookupFunction<Int32 Function(), int Function()>(
    'allblue_fixture_classic_entered',
  );
  final releaseClassic = lib.lookupFunction<Void Function(), void Function()>(
    'allblue_fixture_release_classic',
  );
  final prepareStop = lib.lookupFunction<Void Function(), void Function()>(
    'allblue_fixture_prepare_stop',
  );
  final stopEntered = lib.lookupFunction<Int32 Function(), int Function()>(
    'allblue_fixture_stop_entered',
  );
  final releaseStop = lib.lookupFunction<Void Function(), void Function()>(
    'allblue_fixture_release_stop',
  );
  final stops = lib.lookupFunction<Int32 Function(), int Function()>(
    'allblue_fixture_completed_stops',
  );

  Future<void> waitFor(int Function() entered, String operation) async {
    final timer = Stopwatch()..start();
    while (entered() == 0) {
      if (timer.elapsed > const Duration(seconds: 5)) {
        throw StateError('Never entered native $operation');
      }
      await Future<void>.delayed(const Duration(milliseconds: 1));
    }
  }

  for (final (index, interactive, expected) in [
    (1, false, 'passive'),
    (2, true, 'interactive')
  ]) {
    prepareStop();
    final pending = openDiscoveryStream(
      transport: Transport.ble,
      interactive: interactive,
    ).first;
    await waitFor(stopEntered, 'BLE teardown');
    releaseStop();
    final device = await pending;
    if (device.id != expected || stops() != index) {
      throw StateError(
          'BLE startup or teardown failed for $expected discovery');
    }
  }

  prepareClassic();
  prepareStop();
  final result = discoverClassic(const ClassicDiscoveryOptions()).toList();
  await waitFor(classicEntered, 'Classic startup');
  releaseClassic();
  await waitFor(stopEntered, 'Classic teardown');
  releaseStop();
  if ((await result).single.id != 'classic' || stops() != 3) {
    throw StateError('Classic discovery did not deliver a result and close');
  }

  prepareClassic();
  prepareStop();
  final subscription = discoverClassic(const ClassicDiscoveryOptions()).listen(
    (_) => throw StateError('Received a result after cancellation'),
  );
  await waitFor(classicEntered, 'Classic startup');
  final cancellation = subscription.cancel();
  releaseClassic();
  await waitFor(stopEntered, 'cancelled Classic teardown');
  releaseStop();
  await cancellation;
  if (stops() != 4) {
    throw StateError('Cancelled Classic startup leaked its handle');
  }
}
