import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../exception.dart';
import '../net.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'net_structs.dart';
import 'wifi_state.dart';

export 'classic_discovery.dart' show discoverClassic;
export 'net_discovery.dart' show discoverNet, nativeNetInterfaces;

typedef _Point = Void Function(Pointer<NativeWifiPoint>, Pointer<Void>);
typedef _Info = Void Function(Pointer<NativeWifiInfo>, Pointer<Void>);

String? _text(Pointer<Utf8> ptr) => ptr == nullptr ? null : ptr.toDartString();
WifiHotspotInfo _info(Pointer<NativeWifiInfo> p) {
  final i = p.ref;
  final radio = AllblueNativeLibrary.instance.library.lookupFunction<
      Pointer<NativeWifiRadio> Function(Pointer<NativeWifiInfo>),
      Pointer<NativeWifiRadio> Function(
          Pointer<NativeWifiInfo>)>('allblue_wifi_info_radio')(p);
  return WifiHotspotInfo(
      bssid: radio == nullptr ? null : _text(radio.ref.bssid),
      rssiDbm:
          radio == nullptr || radio.ref.hasRssi == 0 ? null : radio.ref.rssiDbm,
      frequencyMhz: radio == nullptr || radio.ref.frequencyMhz == 0
          ? null
          : radio.ref.frequencyMhz,
      seenTimestampMs: radio == nullptr || radio.ref.hasTimestamp == 0
          ? null
          : radio.ref.seenTimestampMs,
      ssid: i.ssid.toDartString(),
      prefixLen: i.prefixLen,
      gatewayIp: _text(i.gatewayIp),
      binding: NetworkBinding(
          interfaceName: _text(i.bind.interfaceName),
          interfaceIndex:
              i.bind.interfaceIndex == 0 ? null : i.bind.interfaceIndex,
          networkHandle:
              i.bind.networkHandle == 0 ? null : i.bind.networkHandle,
          localIp: _text(i.bind.localIp)));
}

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
          final radio = lib.library.lookupFunction<
                  Pointer<NativeWifiRadio> Function(Pointer<NativeWifiPoint>),
                  Pointer<NativeWifiRadio> Function(Pointer<NativeWifiPoint>)>(
              'allblue_wifi_access_point_radio')(p);
          points.add(WifiAccessPoint(
            p.ref.ssid.toDartString(),
            WifiSecurity.values[p.ref.security],
            bssid: radio == nullptr ? null : _text(radio.ref.bssid),
            rssiDbm: radio == nullptr || radio.ref.hasRssi == 0
                ? null
                : radio.ref.rssiDbm,
            frequencyMhz: radio == nullptr || radio.ref.frequencyMhz == 0
                ? null
                : radio.ref.frequencyMhz,
            seenTimestampMs: radio == nullptr || radio.ref.hasTimestamp == 0
                ? null
                : radio.ref.seenTimestampMs,
          ));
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
          info = _info(p);
        });
        try {
          lib.checkStatus(current(callback.nativeFunction, nullptr));
          return info;
        } finally {
          callback.close();
        }
      });

  static final _pending = <int, WifiConnectToken>{};

  static void cancelConnect() {
    for (final token in _pending.values.toList()) {
      token.cancel();
    }
  }

  static Future<WifiHotspotSession> connect(WifiHotspotConfig config,
      {WifiConnectToken? cancelToken}) async {
    final token = cancelToken ?? WifiConnectToken();
    if (token.isCancelled) {
      throw const ALLBlueCancelledException('Wi-Fi join cancelled');
    }
    if (config.security == WifiSecurity.unsupported) {
      throw const ALLBlueUnsupportedException('Unsupported Wi-Fi security');
    }
    final lib = AllblueNativeLibrary.instance.library;
    final ptr =
        lib.lookupFunction<Pointer<Void> Function(), Pointer<Void> Function()>(
            'allblue_wifi_cancellation_new')();
    if (ptr == nullptr) {
      throw StateError('Cannot allocate Wi-Fi cancellation token');
    }
    final cancel = lib.lookupFunction<Void Function(Pointer<Void>),
        void Function(Pointer<Void>)>('allblue_wifi_cancel');
    void signal() => cancel(ptr);
    _pending[ptr.address] = token;
    token.addListener(signal);
    try {
      final session = await _connect(config, ptr.address);
      if (token.isCancelled) {
        await session.close();
        throw const ALLBlueCancelledException('Wi-Fi join cancelled');
      }
      return session;
    } on ALLBlueException {
      if (token.isCancelled) {
        throw const ALLBlueCancelledException('Wi-Fi join cancelled');
      }
      rethrow;
    } finally {
      token.removeListener(signal);
      _pending.remove(ptr.address);
      lib.lookupFunction<Void Function(Pointer<Void>),
          void Function(Pointer<Void>)>('allblue_wifi_cancellation_free')(ptr);
    }
  }

  static Future<WifiHotspotSession> _connect(
      WifiHotspotConfig config, int cancellation) async {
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
          final opts = nativeWifi(arena, config);
          opts.ref.cancellation = Pointer.fromAddress(cancellation);
          final out = arena<Pointer<Void>>();
          WifiHotspotInfo? result;
          final callback = NativeCallable<_Info>.isolateLocal(
              (Pointer<NativeWifiInfo> p, Pointer<Void> _) {
            result = _info(p);
          });
          try {
            lib.checkStatus(
                connect(opts, callback.nativeFunction, nullptr, out));
            final info = result;
            if (info == null || out.value == nullptr) {
              if (out.value != nullptr) _release(out.value.address);
              throw StateError('Missing Wi-Fi session information');
            }
            return (info, out.value.address);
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
  _Session(this.info, this.address) : _watches = WifiStateWatches() {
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
  final WifiStateWatches _watches;
  Future<void>? _closing;

  @override
  Stream<WifiHotspotState> watchState() => _watches.watch(() => address);

  @override
  Future<void> close() {
    _watches.close();
    _finalizer.detach(this);
    return _closing ??= _close(address);
  }

  static Future<void> _close(int address) =>
      Isolate.run(() => _release(address));
}
