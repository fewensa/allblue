import 'dart:async';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

final class _Driver implements ALLBlueRuntime {
  _Driver(this.device);
  final ALLBlueDevice device;
  final events = StreamController<ALLBlueDevice>.broadcast();
  int? capacity;
  Transport? selected;
  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) =>
      throw UnimplementedError();

  @override
  Future<List<ALLBlueDevice>> devices(
      {Transport transport = Transport.all, DeviceFilter? filter}) async {
    return [if (filter == null || filter(device)) device];
  }

  @override
  Stream<ALLBlueDevice> discover(
      {Transport transport = Transport.all,
      DeviceFilter? filter,
      int queueCapacity = 256}) {
    capacity = queueCapacity;
    selected = transport;
    return events.stream.where((event) => filter == null || filter(event));
  }

  Future<void> close() => events.close();
}

const _usb = ALLBlueDevice(
    id: 'usb',
    name: null,
    transport: Transport.usb,
    detail: UsbDetail(vid: 1, pid: 2));

void main() {
  test('all skips missing APIs while explicit requests report unsupported',
      () async {
    final driver = _Driver(_usb);
    addTearDown(driver.close);
    ALLBlueRuntime unavailable() =>
        throw const ALLBlueUnsupportedException('Unavailable');
    final runtime = CompositeWebRuntime(
        ble: unavailable, usb: () => driver, serial: unavailable);
    expect(await runtime.devices(), [_usb]);
    await expectLater(runtime.devices(transport: Transport.ble),
        throwsA(isA<ALLBlueUnsupportedException>()));
    await expectLater(runtime.discover(transport: Transport.serial),
        emitsError(isA<ALLBlueUnsupportedException>()));
    final received = runtime.discover(queueCapacity: 17).toList();
    await Future<void>.delayed(Duration.zero);
    driver.events.add(_usb);
    await driver.close();
    expect(await received, [_usb]);
    expect(driver.selected, Transport.usb);
    expect(driver.capacity, 17);
  });

  test('cancellation while loading prevents late subscriptions', () async {
    final driver = _Driver(_usb);
    addTearDown(driver.close);
    final loading = Completer<ALLBlueRuntime>();
    final runtime = CompositeWebRuntime(
        ble: () => loading.future,
        usb: () => driver,
        serial: () => loading.future);
    final subscription =
        runtime.discover().listen((_) => fail('Unexpected discovery event'));
    await Future<void>.delayed(Duration.zero);
    expect(driver.events.hasListener, isTrue);
    await subscription.cancel();
    expect(driver.events.hasListener, isFalse);
    loading.complete(driver);
    await Future<void>.delayed(Duration.zero);
    expect(driver.events.hasListener, isFalse);
  });
}
