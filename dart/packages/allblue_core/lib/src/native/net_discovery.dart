import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../device.dart';
import '../net.dart';
import '../transport.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'net_structs.dart';

typedef _Detail = Void Function(Pointer<Void>, Pointer<Void>);

@Native<_Detail>(
    symbol: 'allblue_dart_post_net',
    assetId: 'package:allblue_core/packet_port')
external void _postDetail(Pointer<Void> detail, Pointer<Void> context);

final class _Port extends Struct {
  @Int64()
  external int port;
  external Pointer<NativeFunction<Int8 Function(Int64, Pointer<Dart_CObject>)>>
      post;
  external Pointer<NativeFunction<Pointer<Utf8> Function(Pointer<Void>)>>
      instanceName;
}

Pointer<NativeNetOptions> _options(Arena arena, NetDiscoveryOptions options) {
  final opts = arena<NativeNetOptions>();
  opts.ref
    ..structSize = sizeOf<NativeNetOptions>()
    ..bind = nativeBinding(arena, options.bind)
    ..mdnsDestination = nativeText(arena, options.mdnsDestination)
    ..repeatResponses = options.deduplicateResponses ? 0 : 1
    ..probeCount = options.udpProbes.length
    ..serviceCount = options.mdnsServiceTypes.length
    ..candidateCount = options.tcpCandidates.length;
  if (options.udpProbes.isNotEmpty) {
    final probes = arena<NativeProbe>(options.udpProbes.length);
    opts.ref.probes = probes;
    for (var i = 0; i < options.udpProbes.length; i++) {
      final p = options.udpProbes[i];
      probes[i]
        ..target = p.target.kind.index
        ..host = nativeText(arena, p.target.host)
        ..port = u16(p.port)
        ..responsePort = u16(p.localPort ?? p.responsePort ?? 0)
        ..intervalMs = u32(p.interval.inMilliseconds)
        ..payloadLen = p.payload.length;
      if (p.payload.isNotEmpty) {
        final bytes = arena<Uint8>(p.payload.length);
        bytes.asTypedList(p.payload.length).setAll(0, p.payload);
        probes[i].payload = bytes;
      }
    }
  }
  if (options.mdnsServiceTypes.isNotEmpty) {
    final services = arena<Pointer<Utf8>>(options.mdnsServiceTypes.length);
    opts.ref.services = services;
    for (var i = 0; i < options.mdnsServiceTypes.length; i++) {
      services[i] = nativeText(arena, options.mdnsServiceTypes[i]);
    }
  }
  if (options.tcpCandidates.isNotEmpty) {
    final candidates = arena<NativeCandidate>(options.tcpCandidates.length);
    opts.ref.candidates = candidates;
    for (var i = 0; i < options.tcpCandidates.length; i++) {
      final (host, port) = options.tcpCandidates[i];
      candidates[i]
        ..host = nativeText(arena, host)
        ..port = u16(port);
    }
  }
  return opts;
}

ALLBlueDevice _device(List<Object?> f) {
  final host = f[0]! as String;
  final port = f[1]! as int;
  final interfaceIndex = f[4]! as int;
  final handle = f[6]! as int;
  final binding =
      f[3] == null && f[5] == null && interfaceIndex == 0 && handle == 0
          ? null
          : NetworkBinding(
              interfaceName: f[3] as String?,
              localIp: f[5] as String?,
              interfaceIndex: interfaceIndex == 0 ? null : interfaceIndex,
              networkHandle: handle == 0 ? null : handle);
  final detail = NetDetail(
      host: host,
      port: port,
      protocol: NetProtocol.values[f[2]! as int],
      hostname: f[7] as String?,
      serviceType: f[8] as String?,
      serviceInstanceName: f[10] as String?,
      rawProbeResponse: f[9]! as Uint8List,
      txtRecords: [
        for (var i = 11; i < f.length; i += 2)
          (f[i]! as String, f[i + 1]! as Uint8List)
      ],
      bind: binding);
  return ALLBlueDevice(
      id: Uri(scheme: detail.protocol.name, host: host, port: port).toString(),
      name: (detail.serviceInstanceName?.isNotEmpty ?? false)
          ? detail.serviceInstanceName
          : detail.hostname,
      transport: Transport.net,
      detail: detail);
}

Stream<ALLBlueDevice> discoverNet(NetDiscoveryOptions options) {
  final controller = StreamController<ALLBlueDevice>();
  ReceivePort? messages;
  Pointer<_Port> context = nullptr;
  Pointer<AllblueDiscoverer> scan = nullptr;
  void stop() {
    if (scan != nullptr) {
      AllblueNativeLibrary.instance.bindings.discoverStop(scan);
      scan = nullptr;
    }
    messages?.close();
    if (context != nullptr) {
      calloc.free(context);
      context = nullptr;
    }
  }

  controller.onListen = () {
    try {
      final lib = AllblueNativeLibrary.instance;
      final start = lib.library.lookupFunction<
          Int32 Function(
              Pointer<NativeNetOptions>,
              Pointer<NativeFunction<_Detail>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverer>>),
          int Function(
              Pointer<NativeNetOptions>,
              Pointer<NativeFunction<_Detail>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverer>>)>('allblue_discover_net');
      final port = ReceivePort();
      messages = port;
      port.listen((dynamic message) =>
          controller.add(_device(message as List<Object?>)));
      context = calloc<_Port>();
      context.ref
        ..port = port.sendPort.nativePort
        ..post = NativeApi.postCObject
        ..instanceName =
            lib.library.lookup('allblue_net_service_instance_name');
      using((arena) {
        final out = arena<Pointer<AllblueDiscoverer>>();
        lib.checkStatus(start(
            _options(arena, options),
            Native.addressOf<NativeFunction<_Detail>>(_postDetail),
            context.cast(),
            out));
        scan = out.value;
      });
    } catch (error, stack) {
      stop();
      controller.addError(error, stack);
      unawaited(controller.close());
    }
  };
  controller.onCancel = stop;
  return controller.stream;
}
