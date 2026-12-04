import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

import '../wasm/serial_wasm_abi.dart';
import '../wasm/serial_wasm_channel.dart';

/// Connected Web Serial port adapter backing [SerialWebDriver].
abstract interface class SerialWebPortAdapter implements SerialWebFrameDriver {
  Stream<Uint8List> get readableChunks;

  Stream<void> get disconnects;
}

/// Host adapter representing `navigator.serial` port enumeration and hotplug.
abstract interface class SerialWebHostAdapter {
  Future<List<ALLBlueDevice>> getPorts();

  Stream<ALLBlueDevice> watchConnections();

  Future<SerialWebPortAdapter> openPort(SerialEndpoint endpoint);
}

/// Web Serial (`navigator.serial`) + `allblue_wasm.wasm` runtime driver.
final class SerialWebDriver implements ALLBlueRuntime {
  const SerialWebDriver({required this.wasm, required this.host});

  final SerialWasmAbi wasm;
  final SerialWebHostAdapter host;

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) async {
    if (endpoint is! SerialEndpoint) {
      throw ALLBlueUnsupportedException(
        'SerialWebDriver only handles SerialEndpoint, got ${endpoint.runtimeType}',
      );
    }
    final adapter = await host.openPort(endpoint);
    late final StreamSubscription<Uint8List> readSub;
    late final StreamSubscription<void> disconnectSub;

    final channel = SerialWasmChannel(
      wasm: wasm,
      driver: _ManagedSerialFrameDriver(
        inner: adapter,
        onClose: () async {
          await readSub.cancel();
          await disconnectSub.cancel();
        },
      ),
      ringCapacity: endpoint.ringCapacity,
    );

    readSub = adapter.readableChunks.listen(channel.pushInboundData);
    final source = adapter is DisconnectReasonSource
        ? adapter as DisconnectReasonSource
        : null;
    disconnectSub = adapter.disconnects.listen((_) {
      channel.notifyDisconnected(source?.disconnectReason ??
          const DisconnectReason(DisconnectKind.unknown));
    });
    final early = source?.disconnectReason;
    if (early != null) channel.notifyDisconnected(early);
    return channel;
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) async {
    if (transport != Transport.all && transport != Transport.serial) {
      return const <ALLBlueDevice>[];
    }
    final all = await host.getPorts();
    if (filter == null) {
      return List<ALLBlueDevice>.unmodifiable(all);
    }
    return List<ALLBlueDevice>.unmodifiable(all.where(filter));
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    if (transport != Transport.all && transport != Transport.serial) {
      return const Stream<ALLBlueDevice>.empty();
    }
    final controller = StreamController<ALLBlueDevice>();
    StreamSubscription<ALLBlueDevice>? sub;
    controller.onListen = () {
      sub = host.watchConnections().listen(
        (ALLBlueDevice dev) {
          if (filter == null || filter(dev)) {
            if (!controller.isClosed) {
              controller.add(dev);
            }
          }
        },
        onError: controller.addError,
        onDone: () => unawaited(controller.close()),
      );
    };
    controller.onCancel = () async {
      await sub?.cancel();
      sub = null;
      if (!controller.isClosed) {
        await controller.close();
      }
    };
    return controller.stream;
  }
}

final class _ManagedSerialFrameDriver implements SerialWebFrameDriver {
  _ManagedSerialFrameDriver({required this.inner, required this.onClose});

  final SerialWebPortAdapter inner;
  final Future<void> Function() onClose;

  @override
  int get maxPacketSize => inner.maxPacketSize;

  @override
  Future<void> writeChunk(Uint8List chunk) => inner.writeChunk(chunk);

  @override
  Future<void> close() async {
    await onClose();
    await inner.close();
  }
}
