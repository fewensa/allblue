import 'dart:async';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

void main() {
  group('package:allblue umbrella exports', () {
    test('re-exports core types, endpoints, and ALLBlue entrypoint', () {
      const ble = BleEndpoint(
        deviceId: 'AA:BB:CC:DD:EE:FF',
        profile: BleProfile.ivtFf00,
        writeMode: WriteMode.ivtFf03,
      );
      const classic = ClassicEndpoint(deviceId: '11:22:33:44:55:66');
      const usb =
          UsbEndpoint(vid: 0x0FE6, pid: 0x811E, backend: UsbBackend.auto);
      const serial = SerialEndpoint(
        path: '/dev/ttyUSB0',
        parity: SerialParity.none,
        stopBits: SerialStopBits.one,
        flowControl: SerialFlowControl.none,
      );

      expect(ble.transport, Transport.ble);
      expect(classic.transport, Transport.classic);
      expect(usb.transport, Transport.usb);
      expect(serial.transport, Transport.serial);
      expect(WriteMode.customFlow.code, 1000);
      expect(ALLBlue.devices, isA<Function>());
      expect(ALLBlue.discover, isA<Function>());
      expect(ALLBlue.open, isA<Function>());
    });

    test(
        'executes end-to-end echo loopback and Broadcast-Tee via umbrella import',
        () async {
      final ch = await CustomLoopbackChannel.open(
        maxPacketSize: 32,
        echoWrites: true,
      );
      try {
        final tap = BytesBuilder(copy: false);
        final payload = Uint8List.fromList([10, 20, 30, 40, 50, 60]);
        final done = Completer<void>();
        final sub = ch.watch().listen((chunk) {
          tap.add(chunk);
          if (tap.length >= payload.length && !done.isCompleted) {
            done.complete();
          }
        });

        await ch.write(payload);
        final echoed = await ch.readExact(
          payload.length,
          timeout: const Duration(seconds: 2),
        );
        await done.future.timeout(const Duration(seconds: 2));

        expect(echoed, payload);
        expect(tap.toBytes(), payload);
        await sub.cancel();
      } finally {
        await ch.close();
      }
      expect(ch.state, ConnectionState.disconnected);
    }, testOn: 'vm');
  });
}
