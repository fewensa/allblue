import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../net.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'net_structs.dart';

export 'net_discovery.dart' show discoverNet;

typedef _Point = Void Function(Pointer<NativeWifiPoint>, Pointer<Void>);
typedef _Info = Void Function(Pointer<NativeWifiInfo>, Pointer<Void>);

String? _text(Pointer<Utf8> ptr) => ptr == nullptr ? null : ptr.toDartString();
WifiHotspotInfo _info(NativeWifiInfo i) => WifiHotspotInfo(
    ssid: i.ssid.toDartString(),
    prefixLen: i.prefixLen,
    gatewayIp: _text(i.gatewayIp),
    binding: NetworkBinding(
        interfaceName: _text(i.bind.interfaceName),
        interfaceIndex:
            i.bind.interfaceIndex == 0 ? null : i.bind.interfaceIndex,
        networkHandle: i.bind.networkHandle == 0 ? null : i.bind.networkHandle,
        localIp: _text(i.bind.localIp)));

abstract final class WifiHotspot {
  static Future<List<WifiAccessPoint>> scan(
          {Duration timeout = const Duration(seconds: 30)}) =>
      Isolate.run(() {
        final lib = AllblueNativeLibrary.instance;
        final scan = lib.library.lookupFunction<
            Int32 Function(
                Uint32, Pointer<NativeFunction<_Point>>, Pointer<Void>),
            int Function(int, Pointer<NativeFunction<_Point>>,
                Pointer<Void>)>('allblue_wifi_scan');
        final points = <WifiAccessPoint>[];
        final callback = NativeCallable<_Point>.isolateLocal(
            (Pointer<NativeWifiPoint> p, Pointer<Void> _) {
          points.add(WifiAccessPoint(
              p.ref.ssid.toDartString(), WifiSecurity.values[p.ref.security]));
        });
        try {
          lib.checkStatus(scan(
              u32(timeout.inMilliseconds), callback.nativeFunction, nullptr));
          return points;
        } finally {
          callback.close();
        }
      });

  static Future<WifiHotspotInfo?> currentNetwork() => Isolate.run(() {
        final lib = AllblueNativeLibrary.instance;
        final current = lib.library.lookupFunction<
            Int32 Function(Pointer<NativeFunction<_Info>>, Pointer<Void>),
            int Function(Pointer<NativeFunction<_Info>>,
                Pointer<Void>)>('allblue_wifi_current');
        WifiHotspotInfo? info;
        final callback = NativeCallable<_Info>.isolateLocal(
            (Pointer<NativeWifiInfo> p, Pointer<Void> _) {
          info = _info(p.ref);
        });
        try {
          lib.checkStatus(current(callback.nativeFunction, nullptr));
          return info;
        } finally {
          callback.close();
        }
      });

  static Future<WifiHotspotSession> connect(WifiHotspotConfig config) async {
    final (info, address) = await Isolate.run(() => using((arena) {
          final lib = AllblueNativeLibrary.instance;
          final connect = lib.library.lookupFunction<
              Int32 Function(
                  Pointer<NativeWifiConfig>,
                  Pointer<NativeFunction<_Info>>,
                  Pointer<Void>,
                  Pointer<Pointer<Void>>),
              int Function(
                  Pointer<NativeWifiConfig>,
                  Pointer<NativeFunction<_Info>>,
                  Pointer<Void>,
                  Pointer<Pointer<Void>>)>('allblue_wifi_connect');
          final opts = arena<NativeWifiConfig>();
          opts.ref
            ..structSize = sizeOf<NativeWifiConfig>()
            ..ssid = nativeText(arena, config.ssid.value)
            ..matchPrefix = config.ssid.isPrefix ? 1 : 0
            ..persistent = config.joinOnce ? 0 : 1
            ..security = config.security.index
            ..passphrase = nativeText(arena, config.passphrase)
            ..timeoutMs = u32(config.timeout.inMilliseconds);
          final out = arena<Pointer<Void>>();
          late WifiHotspotInfo result;
          final callback = NativeCallable<_Info>.isolateLocal(
              (Pointer<NativeWifiInfo> p, Pointer<Void> _) {
            result = _info(p.ref);
          });
          try {
            lib.checkStatus(
                connect(opts, callback.nativeFunction, nullptr, out));
            return (result, out.value.address);
          } finally {
            callback.close();
          }
        }));
    return _Session(info, address);
  }
}

void _release(int address) {
  final lib = AllblueNativeLibrary.instance;
  final close = lib.library.lookupFunction<Int32 Function(Pointer<Void>),
      int Function(Pointer<Void>)>('allblue_wifi_session_close');
  lib.checkStatus(close(Pointer.fromAddress(address)));
}

final class _Session implements WifiHotspotSession {
  _Session(this.info, this.address) {
    _finalizer.attach(this, address, detach: this);
  }
  static final _finalizer = Finalizer<int>((address) {
    try {
      _release(address);
    } catch (_) {/* Explicit close reports errors. */}
  });
  @override
  final WifiHotspotInfo info;
  final int address;
  Future<void>? _closing;
  @override
  Future<void> close() {
    _finalizer.detach(this);
    return _closing ??= _close(address);
  }

  static Future<void> _close(int address) =>
      Isolate.run(() => _release(address));
}
