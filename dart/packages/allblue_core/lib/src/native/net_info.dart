import 'dart:ffi';

import 'package:ffi/ffi.dart';

import '../net_info.dart';
import 'bindings.dart';
import 'library_loader.dart';

final class _NetInfo extends Struct {
  @Array(46)
  external Array<Uint8> localIp;
  @Array(46)
  external Array<Uint8> remoteIp;
  @Uint16()
  external int localPort;
  @Uint16()
  external int remotePort;
  @Uint32()
  external int localScopeId;
  @Uint32()
  external int remoteScopeId;
}

NetInfo? readNetInfo(Pointer<AllblueChannel> channel) {
  final lib = AllblueNativeLibrary.instance;
  // Older ABI-v1 libraries can still open TCP sockets.
  if (!lib.library.providesSymbol('allblue_channel_net_info')) return null;
  final query = lib.library.lookupFunction<
      Int32 Function(Pointer<AllblueChannel>, Pointer<_NetInfo>),
      int Function(Pointer<AllblueChannel>,
          Pointer<_NetInfo>)>('allblue_channel_net_info');
  String? text(Array<Uint8> bytes) {
    final chars = <int>[];
    for (var i = 0; i < 46 && bytes[i] != 0; i++) {
      chars.add(bytes[i]);
    }
    return chars.isEmpty ? null : String.fromCharCodes(chars);
  }

  return using((arena) {
    final out = arena<_NetInfo>();
    lib.checkStatus(query(channel, out));
    final info = out.ref;
    return NetInfo(
        localIp: text(info.localIp),
        remoteIp: text(info.remoteIp),
        localPort: info.localPort == 0 ? null : info.localPort,
        remotePort: info.remotePort == 0 ? null : info.remotePort,
        localScopeId: info.localScopeId == 0 ? null : info.localScopeId,
        remoteScopeId: info.remoteScopeId == 0 ? null : info.remoteScopeId);
  });
}
