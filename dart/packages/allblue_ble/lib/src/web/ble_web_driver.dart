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

abstract interface class BleWebAdvertisementSource {
  Stream<ALLBlueDevice> watchAdvertisements();
}

/// Host adapter representing `navigator.bluetooth` device lookup & GATT open.
abstract interface class BleWebHostAdapter {
  Future<List<ALLBlueDevice>> getDevices();

  Future<BleWebGattAdapter> connect(BleEndpoint endpoint);
}

/// Reports when the host actually starts watching advertisements.
abstract interface class BleWebTrackedAdvertisementSource implements BleWebAdvertisementSource {
  Stream<ALLBlueDevice> watchAdvertisementsWithActivity(void Function() Function() begin);
}

/// Web Bluetooth (`navigator.bluetooth`) + `allblue_wasm.wasm` runtime driver.
final class BleWebDriver implements ALLBlueRuntime, DiscoveryStateRuntime {
  const BleWebDriver({required this.wasm, required this.host});

  static final _registries = Expando<WebDiscoveryState>();
  WebDiscoveryState get _activity => _registries[host] ??= WebDiscoveryState();

  @override
  Future<bool> isDiscovering(Transport transport) async {
    if (transport != Transport.all && transport != Transport.ble) {
      throw const ALLBlueUnsupportedException('Only Web Bluetooth discovery is available');
    }
    return _activity.isActive(Transport.ble);
  }

  @override
  Stream<bool> watchDiscoveryState(Transport transport) {
    if (transport != Transport.all && transport != Transport.ble) {
      return Stream.error(const ALLBlueUnsupportedException('Only Web Bluetooth discovery is available'));
    }
    return _activity.watch(Transport.ble);
  }

  Stream<ALLBlueDevice> discoverUsing(WebDiscoveryState activity) {
    final source = host;
    if (source is BleWebTrackedAdvertisementSource) {
      return activity.monitor(Transport.ble, () =>
          (source as BleWebTrackedAdvertisementSource).watchAdvertisementsWithActivity(() => activity.begin(Transport.ble)),
          trackOnListen: false);
    }
    if (source is BleWebAdvertisementSource) {
      return activity.monitor(Transport.ble, (source as BleWebAdvertisementSource).watchAdvertisements);
    }
    return Stream.fromFuture(devices(transport: Transport.ble)).expand((rows) => rows);
  }

  final BleWasmAbi wasm;
  final BleWebHostAdapter host;

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) async {
    if (endpoint is! BleEndpoint) {
      throw ALLBlueUnsupportedException(
        'BleWebDriver only handles BleEndpoint, got ${endpoint.runtimeType}',
      );
    }
    endpoint.validateBleOptions();
    if (endpoint.preferredMtu != null) {
      throw const ALLBlueUnsupportedException(
          'Web Bluetooth provides no ATT MTU request');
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
      trackedDriver:
          adapter is FrameWriteDriver ? adapter as FrameWriteDriver : null,
      gatt: adapter is BleWebGattOperations
          ? adapter as BleWebGattOperations
          : null,
      interChunkDelay: endpoint.interChunkDelay,
      writeStallTimeout: endpoint.writeStallTimeout,
      ivtFallbackOnCreditTimeout: endpoint.ivtFallbackOnCreditTimeout,
      writeMode: endpoint.writeMode == WriteMode.ivtFf03 &&
              adapter is BleWebGattFlowSupport &&
              !adapter.hasFlowCharacteristic
          ? WriteMode.chunked
          : endpoint.writeMode == WriteMode.defaultMode &&
                  adapter is BleWebGattOperations
              ? (adapter as BleWebGattOperations).profile.writeMode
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
  }) {
    if (transport != Transport.all && transport != Transport.ble) {
      return const Stream.empty();
    }
    final stream = discoverUsing(_activity);
    return filter == null ? stream : stream.where(filter);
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
