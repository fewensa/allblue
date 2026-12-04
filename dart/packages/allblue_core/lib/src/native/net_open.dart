import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../endpoint.dart';
import '../net.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'net_structs.dart';
import 'open_control.dart';

int u16(int value) => RangeError.checkValueInInterval(value, 0, 65535);
int u32(int value) => RangeError.checkValueInInterval(value, 0, 0xffffffff);

Pointer<Utf8> nativeText(Arena arena, String? text) {
  if (text == null) return nullptr;
  if (text.contains('\u0000')) {
    throw ArgumentError('Embedded null in native string');
  }
  return text.toNativeUtf8(allocator: arena);
}

Pointer<NativeBinding> nativeBinding(Arena arena, NetworkBinding? bind) {
  if (bind == null) return nullptr;
  final ptr = arena<NativeBinding>();
  ptr.ref
    ..interfaceName = nativeText(arena, bind.interfaceName)
    ..interfaceIndex = u32(bind.interfaceIndex ?? 0)
    ..localIp = nativeText(arena, bind.localIp)
    ..networkHandle = bind.networkHandle ?? 0;
  return ptr;
}

Pointer<NativeWifiConfig> nativeWifi(Arena arena, WifiHotspotConfig? config) {
  if (config == null) return nullptr;
  final opts = arena<NativeWifiConfig>();
  opts.ref
    ..structSize = sizeOf<NativeWifiConfig>()
    ..ssid = nativeText(arena, config.ssid.value)
    ..matchPrefix = config.ssid.isPrefix ? 1 : 0
    ..persistent = config.joinOnce ? 0 : 1
    ..security = config.security.index
    ..passphrase = nativeText(arena, config.passphrase)
    ..timeoutMs = u32(config.timeout.inMilliseconds);
  return opts;
}

Future<T> withNativeNet<T>(
  NetEndpoint endpoint,
  NativeEndpointCall<T> call,
) =>
    Isolate.run(
      () => using((arena) {
        final lib = AllblueNativeLibrary.instance;
        switch (endpoint) {
          case TcpEndpoint():
            final opts = arena<NativeTcp>();
            opts.ref
              ..structSize = sizeOf<NativeTcp>()
              ..host = nativeText(arena, endpoint.host)
              ..port = u16(endpoint.port)
              ..enableNagle = endpoint.nodelay ? 0 : 1
              ..disableKeepalive = endpoint.keepalive == null ? 1 : 0
              ..timeoutMs = u32(endpoint.connectTimeout.inMilliseconds)
              ..idleSecs = u32(endpoint.keepalive?.idle.inSeconds ?? 0)
              ..intervalSecs = u32(endpoint.keepalive?.interval.inSeconds ?? 0)
              ..retries = u32(endpoint.keepalive?.retries ?? 0)
              ..readBufferCapacity = RangeError.checkNotNegative(
                endpoint.readBufferCapacity,
              )
              ..overflowPolicy = endpoint.overflowPolicy.index
              ..recvBufferSize = RangeError.checkNotNegative(
                endpoint.recvBufferSize ?? 0,
              )
              ..sendBufferSize = RangeError.checkNotNegative(
                endpoint.sendBufferSize ?? 0,
              )
              ..bind = nativeBinding(arena, endpoint.bind)
               ..wifi = nativeWifi(arena, endpoint.wifi);
            final open = lib.library.lookupFunction<
                Int32 Function(
                  Pointer<NativeTcp>,
                  Pointer<Pointer<AllblueChannel>>,
                ),
                int Function(Pointer<NativeTcp>,
                    Pointer<Pointer<AllblueChannel>>)>('allblue_open_tcp');
            return call(lib, 5, opts.cast(), (out) => open(opts, out));
          case UdpEndpoint():
            final opts = arena<NativeUdp>();
            opts.ref
              ..structSize = sizeOf<NativeUdp>()
              ..remoteHost = nativeText(arena, endpoint.remoteHost)
              ..remotePort = u16(endpoint.remotePort)
              ..localPort = u16(endpoint.localPort ?? 0)
              ..maxDatagramSize = u16(endpoint.maxDatagramSize)
              ..broadcast = endpoint.broadcast ? 1 : 0
              ..multicastGroup = nativeText(arena, endpoint.multicastGroup)
              ..bind = nativeBinding(arena, endpoint.bind)
               ..wifi = nativeWifi(arena, endpoint.wifi);
            final open = lib.library.lookupFunction<
                Int32 Function(
                  Pointer<NativeUdp>,
                  Pointer<Pointer<AllblueChannel>>,
                ),
                int Function(Pointer<NativeUdp>,
                    Pointer<Pointer<AllblueChannel>>)>('allblue_open_udp');
            return call(lib, 6, opts.cast(), (out) => open(opts, out));
        }
      }),
    );
