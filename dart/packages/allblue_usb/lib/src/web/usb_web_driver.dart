import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

import '../wasm/usb_wasm_abi.dart';
import '../wasm/usb_wasm_channel.dart';

/// Connected WebUSB bulk device adapter backing [UsbWebDriver].
abstract interface class UsbWebDeviceAdapter implements UsbWebFrameDriver {
  Stream<Uint8List> get bulkInStream;

  Stream<void> get disconnects;
}

/// Host adapter representing `navigator.usb` enumeration and hotplug.
abstract interface class UsbWebHostAdapter {
  Future<List<ALLBlueDevice>> getDevices();

  Stream<ALLBlueDevice> watchConnections();

  Future<UsbWebDeviceAdapter> openDevice(UsbEndpoint endpoint);
}

/// WebUSB (`navigator.usb`) + `allblue_wasm.wasm` runtime driver.
final class UsbWebDriver implements ALLBlueRuntime {
  const UsbWebDriver({required this.wasm, required this.host});

  final UsbWasmAbi wasm;
  final UsbWebHostAdapter host;

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) async {
    if (endpoint is! UsbEndpoint) {
      throw ALLBlueUnsupportedException(
        'UsbWebDriver only handles UsbEndpoint, got ${endpoint.runtimeType}',
      );
    }
    final adapter = await host.openDevice(endpoint);
    late final StreamSubscription<Uint8List> inSub;
    late final StreamSubscription<void> disconnectSub;

    final channel = UsbWasmChannel(
      wasm: wasm,
      driver: _ManagedUsbFrameDriver(
        inner: adapter,
        onClose: () async {
          await inSub.cancel();
          await disconnectSub.cancel();
        },
      ),
      ringCapacity: endpoint.ringCapacity,
    );

    inSub = adapter.bulkInStream.listen(channel.pushInboundData);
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
    if (transport != Transport.all && transport != Transport.usb) {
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
    if (transport != Transport.all && transport != Transport.usb) {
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

final class _ManagedUsbFrameDriver implements UsbWebFrameDriver {
  _ManagedUsbFrameDriver({required this.inner, required this.onClose});

  final UsbWebDeviceAdapter inner;
  final Future<void> Function() onClose;

  @override
  int get maxPacketSize => inner.maxPacketSize;

  @override
  Future<void> transferOut(Uint8List frame) => inner.transferOut(frame);

  @override
  Future<void> close() async {
    await onClose();
    await inner.close();
  }
}
