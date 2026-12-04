import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:allblue_hid/allblue_hid.dart' as hid;

void require(bool ok, String detail) {
  if (!ok) throw StateError(detail);
}

bool reject(ALLBlueDevice device) {
  require(device.toEndpoint() is SerialEndpoint, 'serial endpoint');
  return false;
}

Future<void> bus(String kind) async {
  final env = Platform.environment;
  int id(String key) => int.parse(env[key]!);
  if (kind == 'hid') {
    final devices = await hid.ALLBlueHidDevice.devices(
        filter: (d) => d.vid == id('VHIL_HID_VID') && d.pid == id('VHIL_HID_PID'));
    final dev = await hid.ALLBlueHidDevice.open(devices.single);
    try {
      final data = Uint8List(64)..fillRange(0, 64, 0x53);
      require(await dev.writeOutputReport(0, data) == 64, 'HID output');
      final (report, bytes) = await dev.readInputReport();
      require(report == 0 && bytes.length == 64 && bytes.every((b) => b == 0x53), 'HID input');
    } finally { await dev.close(); }
    return;
  }
  final endpoint = switch (kind) {
    'ble' => BleEndpoint(deviceId: env['VHIL_BLE_ADDR']!),
    'spp' => ClassicEndpoint(
        deviceId: env['VHIL_SPP_ADDR']!, secure: false,
        rfcommChannel: int.tryParse(env['VHIL_RFCOMM_CHANNEL'] ?? ''),
      ),
    'usb' => UsbEndpoint(vid: id('VHIL_USB_VID'), pid: id('VHIL_USB_PID')),
    _ => throw ArgumentError(kind),
  };
  final ch = await ALLBlue.open(endpoint);
  try {
    final data = Uint8List.fromList([0, 83, 255]);
    await ch.write(data, mode: kind == 'ble' ? WriteMode.ivtFf03 : WriteMode.defaultMode);
    final bytes = await ch.readExact(3);
    require(bytes[0] == 0 && bytes[1] == 83 && bytes[2] == 255, 'bus echo');
  } finally { await ch.close(); }
}

Future<void> main() async {
  final kind = Platform.environment['VHIL_CASE']!;
  if (kind != 'serial') return bus(kind);
  final devices = await ALLBlue.devices(transport: Transport.serial, filter: reject);
  require(devices.isEmpty, 'serial predicate');
  final scan = ALLBlue.discover(transport: Transport.serial, filter: reject)
      .listen((_) => throw StateError('filtered discovery event'));
  await scan.cancel();
  final reports = await hid.ALLBlueHidDevice.devices(filter: (_) => false);
  require(reports.isEmpty, 'HID predicate');
  final ch = await ALLBlue.open(SerialEndpoint(path: Platform.environment['VHIL_PTY_PATH']!));
  final watch = StreamIterator(ch.watch());
  final states = ch.watchState().listen((_) {});
  try {
    require(ch.state == ConnectionState.connected && ch.maxPacketSize > 0, 'channel state');
    final marker = watch.moveNext();
    await ch.write(Uint8List.fromList([0xa5]));
    require(await marker && watch.current.single == 0xa5, 'marker');
    await ch.clearReadBuffer();
    require((await ch.tryRead()).isEmpty, 'clear');
    require(WriteMode.customFlow.code == 1000, 'mode');
    await ch.setCustomFlow(CustomFlowConfig(
        initialCredits: 256, initialMtu: 64, parsePacket: (_) => const FlowDecision()));
    final payload = Uint8List.fromList(List.generate(256, (i) => i));
    await ch.write(payload, mode: WriteMode.customFlow);
    final first = await ch.read(maxBytes: 1);
    final pull = [...first, ...await ch.readExact(255)];
    final seen = <int>[];
    while (seen.length < 256) {
      require(await watch.moveNext(), 'watch ended');
      seen.addAll(watch.current);
    }
    require(pull.length == 256 && seen.length == 256, 'frame size');
    for (var i = 0; i < 256; i++) {
      require(pull[i] == i && seen[i] == i, 'byte $i');
    }
  } finally {
    await watch.cancel();
    await states.cancel();
    await ch.close();
  }
}
