import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../device.dart';
import '../exception.dart';
import '../net.dart';
import '../transport.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'net_structs.dart';

typedef _Detail = Void Function(Pointer<Void>, Pointer<Void>);
typedef _Interface = Void Function(Pointer<NativeNetInterface>, Pointer<Void>);

Future<List<NetInterface>> nativeNetInterfaces() => Isolate.run(() {
  final lib = AllblueNativeLibrary.instance;
  if (!lib.library.providesSymbol('allblue_net_interfaces')) {
    throw const ALLBlueUnsupportedException(
      'Interface enumeration is unavailable',
    );
  }
  final query = lib.library
      .lookupFunction<
        Int32 Function(Pointer<NativeFunction<_Interface>>, Pointer<Void>),
        int Function(Pointer<NativeFunction<_Interface>>, Pointer<Void>)
      >('allblue_net_interfaces');
  final rows = <NetInterface>[];
  String? text(Pointer<Utf8> p) => p == nullptr ? null : p.toDartString();
  final callback = NativeCallable<_Interface>.isolateLocal((
    Pointer<NativeNetInterface> p,
    Pointer<Void> _,
  ) {
    final row = p.ref;
    rows.add(
      NetInterface(
        NetworkBinding(
          interfaceName: text(row.bind.interfaceName),
          interfaceIndex: row.bind.interfaceIndex == 0
              ? null
              : row.bind.interfaceIndex,
          localIp: text(row.bind.localIp),
          networkHandle: row.bind.networkHandle == 0
              ? null
              : row.bind.networkHandle,
        ),
        row.prefixLen,
        row.kind >= 0 && row.kind < NetInterfaceKind.values.length
            ? NetInterfaceKind.values[row.kind]
            : NetInterfaceKind.unknown,
      ),
    );
  });
  try {
    lib.checkStatus(query(callback.nativeFunction, nullptr));
    return rows;
  } finally {
    callback.close();
  }
});

@Native<_Detail>(
  symbol: 'allblue_dart_post_net',
  assetId: 'package:allblue_core/packet_port',
)
external void _postDetail(Pointer<Void> detail, Pointer<Void> context);

@Native<NativeNetFinished>(
  symbol: 'allblue_dart_complete_net',
  assetId: 'package:allblue_core/packet_port',
)
external void _postFinished(
  int status,
  Pointer<Utf8> diagnostic,
  Pointer<Void> ctx,
);

final class _Port extends Struct {
  @Int64()
  external int port;
  external Pointer<NativeFunction<Int8 Function(Int64, Pointer<Dart_CObject>)>>
  post;
  external Pointer<NativeFunction<Pointer<Utf8> Function(Pointer<Void>)>>
  instanceName;
}

Pointer<NativeNetOptions> _options(
  Arena arena,
  NetDiscoveryOptions options,
  bool deferUdpMatch,
) {
  final opts = arena<NativeNetOptions>();
  opts.ref
    ..structSize = sizeOf<NativeNetOptions>()
    ..bind = nativeBinding(arena, options.bind)
    ..mdnsDestination = nativeText(arena, options.mdnsDestination)
    ..repeatResponses = options.deduplicateResponses ? 0 : 1
    ..onFinished = Native.addressOf<NativeFunction<NativeNetFinished>>(
      _postFinished,
    )
    ..stopUdpOnFirstMatch = options.stopUdpOnFirstMatch ? 1 : 0
    ..deferUdpMatch = deferUdpMatch ? 1 : 0
    ..probeCount = options.udpProbes.length
    ..serviceCount = options.mdnsServiceTypes.length
    ..candidateCount = options.tcpCandidates.length;
  if (options.udpProbes.isNotEmpty) {
    final probes = arena<NativeProbe>(options.udpProbes.length);
    final schedules = arena<NativeProbeSchedule>(options.udpProbes.length);
    opts.ref
      ..probes = probes
      ..schedules = schedules;
    for (var i = 0; i < options.udpProbes.length; i++) {
      final p = options.udpProbes[i];
      schedules[i]
        ..startAfterMs = u32(p.startAfter.inMilliseconds)
        ..maxHosts = u16(p.target.maxHosts);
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

Stream<ALLBlueDevice> discoverNet(
  NetDiscoveryOptions options, {
  bool Function(ALLBlueDevice)? filter,
  bool interactive = false,
}) {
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
      final deferUdpMatch = options.stopUdpOnFirstMatch && filter != null;
      final needsScheduling =
          options.stopUdpOnFirstMatch ||
          options.udpProbes.any(
            (p) =>
                p.startAfter != Duration.zero ||
                p.target.kind.index >= UdpProbeKind.directedBroadcast.index,
          );
      const acceptSymbol = 'allblue_net_accept_udp';
      if (needsScheduling && !lib.library.providesSymbol(acceptSymbol)) {
        throw const ALLBlueUnsupportedException(
          'UDP probe scheduling is unavailable',
        );
      }
      final accept = deferUdpMatch
          ? lib.library.lookupFunction<
              Int32 Function(Pointer<AllblueDiscoverer>),
              int Function(Pointer<AllblueDiscoverer>)
            >(acceptSymbol)
          : null;
      final port = ReceivePort();
      messages = port;
      var accepted = false;
      port.listen((dynamic message) {
        if (scan == nullptr) return;
        final fields = message as List<Object?>;
        if (fields[0] case final int status) {
          if (status != 0) {
            controller.addError(
              ALLBlueException.fromStatus(status, fields[1] as String? ?? ''),
            );
          }
          stop();
          unawaited(controller.close());
          return;
        }
        try {
          final device = _device(fields);
          final detail = device.detail;
          final probe =
              detail is NetDetail &&
              detail.protocol == NetProtocol.udp &&
              detail.serviceType == null;
          if ((probe && accepted) ||
              !(filter?.call(device) ?? true) ||
              scan == nullptr) {
            return;
          }
          if (probe && accept != null) {
            lib.checkStatus(accept(scan));
            accepted = true;
          }
          controller.add(device);
        } catch (error, stack) {
          if (!controller.isClosed) controller.addError(error, stack);
        }
      });
      context = calloc<_Port>();
      context.ref
        ..port = port.sendPort.nativePort
        ..post = NativeApi.postCObject
        ..instanceName = lib.library.lookup(
          'allblue_net_service_instance_name',
        );
      using((arena) {
        final out = arena<Pointer<AllblueDiscoverer>>();
        lib.checkStatus(
          _start(
            lib,
            _options(arena, options, deferUdpMatch),
            context.cast(),
            out,
            interactive,
          ),
        );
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

int _start(
  AllblueNativeLibrary lib,
  Pointer<NativeNetOptions> options,
  Pointer<Void> context,
  Pointer<Pointer<AllblueDiscoverer>> out,
  bool interactive,
) {
  const symbol = 'allblue_discover_net_with_access';
  final callback = Native.addressOf<NativeFunction<_Detail>>(_postDetail);
  if (lib.library.providesSymbol(symbol)) {
    final start = lib.library.lookupFunction<
        Int32 Function(
            Pointer<NativeNetOptions>,
            Uint8,
            Pointer<Void>,
            Pointer<NativeFunction<_Detail>>,
            Pointer<Void>,
            Pointer<Pointer<AllblueDiscoverer>>),
        int Function(
            Pointer<NativeNetOptions>,
            int,
            Pointer<Void>,
            Pointer<NativeFunction<_Detail>>,
            Pointer<Void>,
            Pointer<Pointer<AllblueDiscoverer>>)>(symbol);
    return start(options, interactive ? 1 : 0, nullptr, callback, context, out);
  }
  if (interactive) {
    throw const ALLBlueUnsupportedException(
        'Configured network access is unavailable');
  }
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
  return start(options, callback, context, out);
}