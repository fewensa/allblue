import 'dart:convert';
import 'dart:io';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  test('public discovery copies all borrowed advertisement values', () async {
    final fixture = jsonDecode(await File(
      '../../../tests/sdk-contract/fixtures/ble-advertisement.json',
    ).readAsString()) as Map<String, dynamic>;
    final devices = await ALLBlue.devices(transport: Transport.ble);
    final device = devices.first;
    final detail = device.detail as BleDetail;
    expect(device.id, fixture['id']);
    expect((device.toEndpoint() as BleEndpoint).deviceId, device.id);
    expect(device.name, fixture['displayName']);
    expect(detail.localName, fixture['localName']);
    expect(detail.address, isNull);
    expect(detail.txPowerDbm, fixture['txPowerDbm']);
    expect(
        detail.manufacturerData.map((r) => {'companyId': r.$1, 'data': r.$2}),
        fixture['manufacturerData']);
    expect(Map.fromEntries(detail.serviceData.map((r) => MapEntry(r.$1, r.$2))),
        fixture['serviceData']);
    expect(
        () => detail.manufacturerData.first.$2[0] = 0, throwsUnsupportedError);
    expect(() => detail.serviceData.clear(), throwsUnsupportedError);
    final missing = devices.last.detail as BleDetail;
    expect([missing.address, missing.txPowerDbm, missing.localName],
        everyElement(isNull));
    expect(missing.manufacturerData, isEmpty);
    expect(missing.serviceData, isEmpty);
  });
}
