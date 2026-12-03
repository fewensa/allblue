import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  group('Core enums and ABI codes', () {
    test('Transport maps canonical ABI codes 0..4', () {
      expect(Transport.all.code, 0);
      expect(Transport.ble.code, 1);
      expect(Transport.classic.code, 2);
      expect(Transport.usb.code, 3);
      expect(Transport.serial.code, 4);
      for (final t in Transport.values) {
        expect(Transport.fromCode(t.code), t);
      }
      expect(() => Transport.fromCode(99), throwsArgumentError);
    });

    test('ConnectionState maps canonical ABI codes 0..3', () {
      expect(ConnectionState.connecting.code, 0);
      expect(ConnectionState.connected.code, 1);
      expect(ConnectionState.disconnecting.code, 2);
      expect(ConnectionState.disconnected.code, 3);
      for (final state in ConnectionState.values) {
        expect(ConnectionState.fromCode(state.code), state);
      }
      expect(ConnectionState.fromCode(42), ConnectionState.disconnected);
    });

    test('WriteMode maps canonical ABI codes including customFlow = 1000', () {
      expect(WriteMode.defaultMode.code, 0);
      expect(WriteMode.singlePacket.code, 1);
      expect(WriteMode.chunked.code, 2);
      expect(WriteMode.ivtFf03.code, 3);
      expect(WriteMode.customFlow.code, 1000);
      for (final mode in WriteMode.values) {
        expect(WriteMode.fromCode(mode.code), mode);
      }
      expect(() => WriteMode.fromCode(500), throwsArgumentError);
    });

    test('Transport option enums match C ABI constants', () {
      expect(BleProfile.auto.code, 0);
      expect(BleProfile.ivtFf00.code, 1);
      expect(BleProfile.fscUart.code, 2);
      expect(BleProfile.custom.code, 1000);

      expect(UsbBackend.auto.code, 0);
      expect(UsbBackend.usbPrint.code, 1);
      expect(UsbBackend.winUsb.code, 2);
      expect(UsbBackend.libusb.code, 3);

      expect(SerialParity.none.code, 0);
      expect(SerialParity.odd.code, 1);
      expect(SerialParity.even.code, 2);

      expect(SerialStopBits.one.code, 1);
      expect(SerialStopBits.two.code, 2);

      expect(SerialFlowControl.none.code, 0);
      expect(SerialFlowControl.rtsCts.code, 1);
      expect(SerialFlowControl.xonXoff.code, 2);
    });
  });

  group('ALLBlueException mapping', () {
    test('maps every C status -1..-11 to its sealed exception subclass', () {
      expect(ALLBlueException.fromStatus(-11), isA<ALLBlueCancelledException>());
      expect(ALLBlueErrorCode.fromStatus(-11), ALLBlueErrorCode.cancelled);
      expect(WifiSecurity.values[3], WifiSecurity.unsupported);
      expect(
        ALLBlueException.fromStatus(-1, 'bad'),
        isA<ALLBlueInvalidArgException>(),
      );
      expect(
        ALLBlueException.fromStatus(-2, 'missing'),
        isA<ALLBlueNotFoundException>(),
      );
      expect(
        ALLBlueException.fromStatus(-3, 'denied'),
        isA<ALLBluePermissionException>(),
      );
      expect(
        ALLBlueException.fromStatus(-4, 'late'),
        isA<ALLBlueTimeoutException>(),
      );
      expect(
        ALLBlueException.fromStatus(-5, 'closed'),
        isA<ALLBlueDisconnectedException>(),
      );
      expect(
        ALLBlueException.fromStatus(-6, 'big'),
        isA<ALLBluePacketTooBigException>(),
      );
      expect(
        ALLBlueException.fromStatus(-7, 'nope'),
        isA<ALLBlueUnsupportedException>(),
      );
      expect(
        ALLBlueException.fromStatus(-8, 'busy'),
        isA<ALLBlueBusyException>(),
      );
      expect(
        ALLBlueException.fromStatus(-9, 'io'),
        isA<ALLBlueIoException>(),
      );
      expect(
        ALLBlueException.fromStatus(-10, 'internal'),
        isA<ALLBlueInternalException>(),
      );
      expect(
        ALLBlueException.fromStatus(-999),
        isA<ALLBlueInternalException>(),
      );
    });
  });

  group('ALLBlueDevice.toEndpoint', () {
    test('constructs matching endpoints for all 4 DeviceDetail variants', () {
      final ble = ALLBlueDevice(
        id: 'AA:BB:CC:DD:EE:FF',
        name: 'Printer-BLE',
        transport: Transport.ble,
        detail: BleDetail(
          rssi: -55,
          connectable: true,
          serviceUuids: const ['ff00'],
          manufacturerData: [
            (0x004C, Uint8List.fromList([1, 2]))
          ],
        ),
      );
      final bleEp = ble.toEndpoint();
      expect(bleEp, isA<BleEndpoint>());
      expect((bleEp as BleEndpoint).deviceId, 'AA:BB:CC:DD:EE:FF');

      const classic = ALLBlueDevice(
        id: '11:22:33:44:55:66',
        name: 'Printer-SPP',
        transport: Transport.classic,
        detail: ClassicDetail(
          paired: true,
          rssi: -60,
          sppUuids: ['00001101-0000-1000-8000-00805f9b34fb'],
          mfiProtocols: ['com.example.printer'],
        ),
      );
      final classicEp = classic.toEndpoint();
      expect(classicEp, isA<ClassicEndpoint>());
      expect(
        (classicEp as ClassicEndpoint).sppUuid,
        '00001101-0000-1000-8000-00805f9b34fb',
      );
      expect(classicEp.mfiProtocol, 'com.example.printer');

      const usb = ALLBlueDevice(
        id: 'usb:0fe6:811e',
        name: 'Thermal-USB',
        transport: Transport.usb,
        detail: UsbDetail(
          vid: 0x0FE6,
          pid: 0x811E,
          serialNumber: 'SN123',
          interfaceNumber: 0,
        ),
      );
      final usbEp = usb.toEndpoint();
      expect(usbEp, isA<UsbEndpoint>());
      expect((usbEp as UsbEndpoint).vid, 0x0FE6);
      expect(usbEp.deviceId, usb.id);
      expect(usbEp.pid, 0x811E);
      expect(usbEp.serialNumber, 'SN123');
      expect(usbEp.interfaceNumber, 0);

      const serial = ALLBlueDevice(
        id: '/dev/ttyUSB0',
        name: 'USB UART',
        transport: Transport.serial,
        detail: SerialDetail(path: '/dev/ttyUSB0', vid: 0x10C4, pid: 0xEA60),
      );
      final serialEp = serial.toEndpoint();
      expect(serialEp, isA<SerialEndpoint>());
      expect((serialEp as SerialEndpoint).path, '/dev/ttyUSB0');
      expect(serialEp.vid, 0x10C4);
      expect(serialEp.pid, 0xEA60);
    });
  });

  group('FlowDecision & ALLBlue runtime override', () {
    test('FlowDecision value equality works', () {
      const a = FlowDecision(creditDelta: 4, newMtu: 180);
      const b = FlowDecision(creditDelta: 4, newMtu: 180);
      const c = FlowDecision(creditDelta: 2, newMtu: 180);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(c));
    });

    test('ALLBlue.registerRuntime delegates devices and discover', () async {
      final mockDev = const ALLBlueDevice(
        id: '/dev/mock0',
        name: 'MockPort',
        transport: Transport.serial,
        detail: SerialDetail(path: '/dev/mock0'),
      );
      ALLBlue.registerRuntime(_FakeRuntime([mockDev]));
      addTearDown(() => ALLBlue.registerRuntime(null));

      final snapshot = await ALLBlue.devices(
        transport: Transport.serial,
        filter: (d) => d.name == 'MockPort',
      );
      expect(snapshot, hasLength(1));
      expect(snapshot.first.id, '/dev/mock0');

      final live = await ALLBlue.discover(transport: Transport.serial).first;
      expect(live.id, '/dev/mock0');
    });
  });
}

final class _FakeRuntime implements ALLBlueRuntime {
  _FakeRuntime(this.items);

  final List<ALLBlueDevice> items;

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) {
    throw UnimplementedError();
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) async {
    return items.where((d) => filter == null || filter(d)).toList();
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    return Stream<ALLBlueDevice>.fromIterable(
      items.where((d) => filter == null || filter(d)),
    );
  }
}
