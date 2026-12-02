import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

import '../wasm/ble_wasm_abi.dart';
import '../wasm/ble_wasm_channel.dart';

/// Connected Web Bluetooth GATT peripheral adapter backing [BleWebDriver].
abstract interface class BleWebGattAdapter implements BleWebFrameDriver {
  Stream<Uint8List> get notifications;

  Stream<Uint8List> get flowNotifications;

  Stream<void> get disconnects;
}

/// Optional capability reported by GATT adapters after characteristic discovery.
abstract interface class BleWebGattFlowSupport implements BleWebGattAdapter {
  bool get hasFlowCharacteristic;
}

/// Host adapter representing `navigator.bluetooth` device lookup & GATT open.
abstract interface class BleWebHostAdapter {
  Future<List<ALLBlueDevice>> getDevices();

  Future<BleWebGattAdapter> connect(BleEndpoint endpoint);
}

/// Web Bluetooth (`navigator.bluetooth`) + `allblue_wasm.wasm` runtime driver.
final class BleWebDriver implements ALLBlueRuntime {
  const BleWebDriver({required this.wasm, required this.host});

  final BleWasmAbi wasm;
  final BleWebHostAdapter host;

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) async {
    if (endpoint is! BleEndpoint) {
      throw ALLBlueUnsupportedException(
        'BleWebDriver only handles BleEndpoint, got ${endpoint.runtimeType}',
      );
    }
    final adapter = await host.connect(endpoint);
    late final StreamSubscription<Uint8List> dataSub;
    late final StreamSubscription<Uint8List> flowSub;
    late final StreamSubscription<void> disconnectSub;

    final frameDriver = _ManagedBleFrameDriver(
      inner: adapter,
      onClose: () async {
        await dataSub.cancel();
        await flowSub.cancel();
        await disconnectSub.cancel();
      },
    );

    final channel = BleWasmChannel(
      wasm: wasm,
      driver: frameDriver,
      ringCapacity: endpoint.ringCapacity,
      writeMode: endpoint.writeMode == WriteMode.ivtFf03 &&
              adapter is BleWebGattFlowSupport &&
              !adapter.hasFlowCharacteristic
          ? WriteMode.chunked
          : endpoint.writeMode,
      overrideChunkSize: endpoint.overrideChunkSize,
      initialCustomFlow: endpoint.customFlow,
    );

    dataSub = adapter.notifications.listen(channel.pushInboundData);
    flowSub = adapter.flowNotifications.listen(channel.pushFlowControl);
    disconnectSub = adapter.disconnects.listen((_) {
      channel.notifyDisconnected();
    });

    return channel;
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) async {
    if (transport != Transport.all && transport != Transport.ble) {
      return const <ALLBlueDevice>[];
    }
    final all = await host.getDevices();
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
  }) async* {
    final snapshot = await devices(transport: transport, filter: filter);
    for (final dev in snapshot) {
      yield dev;
    }
  }
}

final class _ManagedBleFrameDriver implements BleWebFrameDriver {
  _ManagedBleFrameDriver({required this.inner, required this.onClose});

  final BleWebGattAdapter inner;
  final Future<void> Function() onClose;

  @override
  int get maxPacketSize => inner.maxPacketSize;

  @override
  Future<void> sendFrame(Uint8List frame) => inner.sendFrame(frame);

  @override
  Future<void> close() async {
    await onClose();
    await inner.close();
  }
}
