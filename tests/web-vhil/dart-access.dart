import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';

Future<JSString> exercise(String transport) async {
  final template = switch (transport) {
    'ble' => const BleEndpoint(deviceId: '', profile: BleProfile.ivtFf00),
    'usb' => const UsbEndpoint(vid: 0x0fe6, pid: 0x811e),
    'serial' => const SerialEndpoint(path: '', vid: 0x0403, pid: 0x6001),
    _ => throw ArgumentError(transport),
  };
  final grant = await ALLBlue.requestAccess(AccessRequest.select(template));
  if (grant.status != AccessStatus.ready) return grant.status.name.toJS;
  final endpoint = grant.endpoint!;
  final status = await ALLBlue.accessStatus(AccessRequest.open(endpoint));
  status.require();
  return roundTrip(endpoint);
}

Future<JSString> exerciseUsbSerial() async {
  const prefix = UsbEndpoint(vid: 0x0fe6, pid: 0x811e, serialNumber: 'serial');
  final prefixStatus = await ALLBlue.accessStatus(AccessRequest.open(prefix));
  if (prefixStatus.status != AccessStatus.unavailable) {
    throw StateError('A prefix matched a different serial');
  }
  const exact = UsbEndpoint(
      vid: 0x0fe6, pid: 0x811e, serialNumber: 'serial\x00suffix');
  final exactStatus = await ALLBlue.accessStatus(AccessRequest.open(exact));
  exactStatus.require();
  final device = (await ALLBlue.devices(transport: Transport.usb)).single;
  final detail = device.detail as UsbDetail;
  if (device.name != 'Printer' || detail.serialNumber != 'serial') {
    throw StateError('Unexpected USB descriptors');
  }
  if ((exactStatus.endpoint as UsbEndpoint).deviceId != device.id) {
    throw StateError('Exact serial resolved the wrong device');
  }
  return roundTrip(device.toEndpoint());
}

Future<JSString> roundTrip(ALLBlueEndpoint endpoint) async {
  final channel = await ALLBlue.open(endpoint, interactive: false);
  try {
    final watched = channel.watch().first;
    await channel.write(Uint8List.fromList([42]));
    final bytes = await watched.timeout(const Duration(seconds: 3));
    return (bytes.single == 42 ? 'ready' : 'wrong payload').toJS;
  } finally {
    await channel.close();
  }
}

void main() {
  ALLBlueWeb.configure(wasmSource: '/allblue_wasm.wasm');
  globalContext['dartAccess'] = ((JSString t) => exercise(t.toDart).toJS).toJS;
  globalContext['dartUsbSerial'] = (() => exerciseUsbSerial().toJS).toJS;
}
