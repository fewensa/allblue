import 'dart:ffi';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/src/native/library_loader.dart';
import 'package:allblue_core/src/native/port_callbacks.dart';

void main() {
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
}
