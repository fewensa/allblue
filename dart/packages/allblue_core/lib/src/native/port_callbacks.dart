import 'dart:ffi';

import 'package:ffi/ffi.dart';

import 'library_loader.dart';
import 'net_structs.dart';

typedef _Detail = Void Function(Pointer<Void>, Pointer<Void>);
typedef _Complete = Void Function(Pointer<Void>);

const _asset = 'package:allblue_core/packet_port';
const _packet = 'allblue_dart_post_packet';
const _submitted = 'allblue_dart_post_submitted';
const _net = 'allblue_dart_post_net';
const _netFinished = 'allblue_dart_complete_net';
const _classic = 'allblue_dart_post_classic';
const _classicFinished = 'allblue_dart_complete_classic';

@Native<_Detail>(symbol: _packet, assetId: _asset)
external void _postPacket(Pointer<Void> packet, Pointer<Void> context);

@Native<_Complete>(symbol: _submitted, assetId: _asset)
external void _postSubmitted(Pointer<Void> context);

@Native<_Detail>(symbol: _net, assetId: _asset)
external void _postNet(Pointer<Void> detail, Pointer<Void> context);

@Native<NativeNetFinished>(symbol: _netFinished, assetId: _asset)
external void _completeNet(
  int status,
  Pointer<Utf8> diagnostic,
  Pointer<Void> context,
);

@Native<_Detail>(symbol: _classic, assetId: _asset)
external void _postClassic(Pointer<Void> device, Pointer<Void> context);

@Native<_Complete>(symbol: _classicFinished, assetId: _asset)
external void _completeClassic(Pointer<Void> context);

final postPacket = _resolve(
  _packet,
  () => Native.addressOf<NativeFunction<_Detail>>(_postPacket),
);
final postSubmitted = _resolve(
  _submitted,
  () => Native.addressOf<NativeFunction<_Complete>>(_postSubmitted),
);
final postNet = _resolve(
  _net,
  () => Native.addressOf<NativeFunction<_Detail>>(_postNet),
);
final completeNet = _resolve(
  _netFinished,
  () => Native.addressOf<NativeFunction<NativeNetFinished>>(_completeNet),
);
final postClassic = _resolve(
  _classic,
  () => Native.addressOf<NativeFunction<_Detail>>(_postClassic),
);
final completeClassic = _resolve(
  _classicFinished,
  () => Native.addressOf<NativeFunction<_Complete>>(_completeClassic),
);

Pointer<T> _resolve<T extends NativeType>(
  String symbol,
  Pointer<T> Function() fromAsset,
) {
  try {
    return fromAsset();
  } on ArgumentError {
    // HarmonyOS bundles these callbacks in liballblue.so.
    return AllblueNativeLibrary.instance.library.lookup<T>(symbol);
  }
}
