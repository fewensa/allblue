import 'dart:io';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';

void expectEqual(Object? actual, Object? expected) {
  if (actual != expected) throw StateError('Expected $expected, got $actual');
}

Future<void> receipt(
  ALLBlueEndpoint endpoint,
  String tag, {
  required bool interactive,
}) async {
  final channel = await ALLBlue.open(endpoint, interactive: interactive);
  try {
    await channel.write(Uint8List.fromList([0x53]));
    expectEqual((await channel.readExact(1)).single, tag.codeUnitAt(0));
  } finally {
    await channel.close();
  }
}

Future<void> borrowedDescriptor() async {
  final fd = int.parse(Platform.environment['USB_NATIVE_FD']!);
  final target = UsbEndpoint(
    vid: 0x1209,
    pid: 1,
    deviceId: 'borrowed-fd',
    androidFd: fd,
  );
  final request = AccessRequest.open(target);
  final access = await ALLBlue.requestAccess(request);
  expectEqual(access.status, AccessStatus.ready);
  final prepared = access.endpoint as UsbEndpoint;
  expectEqual(prepared.androidFd, fd);
  for (final interactive in [false, true]) {
    try {
      await (await ALLBlue.open(prepared, interactive: interactive)).close();
      throw StateError('Unexpected USB channel for /dev/null');
    } on ALLBlueInvalidArgException {
      expectEqual(Link('/proc/self/fd/$fd').existsSync(), true);
    }
  }
}

Future<void> main(List<String> args) async {
  if (args.contains('--native-fd')) return borrowedDescriptor();
  const discovery = AccessRequest.discover(Transport.usb);
  expectEqual(
    (await ALLBlue.accessStatus(discovery)).status,
    AccessStatus.ready,
  );
  expectEqual((await ALLBlue.requestAccess(discovery)).endpoint, null);

  final devices = await ALLBlue.devices(transport: Transport.usb);
  expectEqual(devices.length, 2);
  for (final tag in ['A', 'B']) {
    final id = 'attachment-${tag.toLowerCase()}';
    final device = devices.singleWhere((row) => row.id == id);
    final endpoint = device.toEndpoint() as UsbEndpoint;
    final request = AccessRequest.open(endpoint);
    expectEqual((device.detail as UsbDetail).serialNumber, null);
    expectEqual(
      (await ALLBlue.accessStatus(request)).status,
      AccessStatus.permissionNeeded,
    );
    final requested = await ALLBlue.requestAccess(request);
    final failure = switch (Platform.environment['USB_FIXTURE_REPLY']) {
      'denied' => AccessStatus.denied,
      'timeout' => AccessStatus.timeout,
      _ => null,
    };
    if (failure != null) {
      expectEqual(requested.status, failure);
      expectEqual(requested.endpoint, null);
      expectEqual(
        (await ALLBlue.accessStatus(request)).status,
        AccessStatus.permissionNeeded,
      );
      continue;
    }

    expectEqual(requested.status, AccessStatus.ready);
    final prepared = requested.endpoint as UsbEndpoint;
    expectEqual(prepared.deviceId, id);
    expectEqual(prepared.vid, endpoint.vid);
    expectEqual(prepared.pid, endpoint.pid);
    expectEqual(prepared.interfaceNumber, endpoint.interfaceNumber);
    expectEqual(prepared.androidFd, null);
    expectEqual(
      (await ALLBlue.accessStatus(request)).status,
      AccessStatus.ready,
    );
    await receipt(prepared, tag, interactive: false);
    if (tag == 'A') {
      expectEqual(
        (await ALLBlue.accessStatus(request)).status,
        AccessStatus.unavailable,
      );
    } else {
      await receipt(prepared, tag, interactive: false);
    }
  }
}
