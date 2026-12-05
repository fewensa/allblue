import 'dart:async';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

final class _Driver implements ALLBlueRuntime {
  _Driver(this.device);
  final ALLBlueDevice device;
  final events = StreamController<ALLBlueDevice>.broadcast();
  int starts = 0;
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
    starts++;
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
        capabilities: () => {Transport.usb},
        ble: unavailable, usb: () => driver, serial: unavailable);
    ALLBlue.registerRuntime(runtime);
    addTearDown(() => ALLBlue.registerRuntime(null));
    expect(ALLBlue.supportedTransports, {Transport.usb});
    expect(ALLBlue.supportsTransport(Transport.all), isTrue);
    expect(ALLBlue.supportsTransport(Transport.ble), isFalse);
    expect((await runtime.accessStatus(const AccessRequest.discover(Transport.ble))).message,
        contains('not supported in this browser'));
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
  for (final transport in [Transport.usb, Transport.serial]) {
    test(
        '${transport.name} shares the host monitor through the last cancellation',
        () async {
      final driver = _Driver(_usb);
      final runtime = CompositeWebRuntime(
          ble: () => driver, usb: () => driver, serial: () => driver);
      ALLBlue.registerRuntime(runtime);
      addTearDown(() => ALLBlue.registerRuntime(null));
      addTearDown(driver.close);
      final state = StreamIterator(ALLBlue.watchDiscoveryState());
      addTearDown(state.cancel);
      Future<bool> next() async {
        expect(
            await state.moveNext().timeout(const Duration(seconds: 3)), isTrue);
        return state.current;
      }

      expect(await next(), isFalse);
      final first = ALLBlue.discover(transport: transport, filter: (_) => false)
          .listen((_) => fail('filtered device'));
      addTearDown(first.cancel);
      expect(await next(), isTrue);
      final received = Completer<ALLBlueDevice>();
      final second =
          ALLBlue.discover(transport: transport).listen(received.complete);
      addTearDown(second.cancel);
      await Future<void>.delayed(Duration.zero);
      driver.events.add(_usb);
      expect(await received.future, _usb);
      expect(driver.starts, 1);
      await first.cancel();
      expect(await ALLBlue.isDiscovering(transport), isTrue);
      await second.cancel();
      expect(await next(), isFalse);
      expect(driver.events.hasListener, isFalse);
    });
  }

  test('natural completion and host failure both finish activity', () async {
    for (final failScan in [false, true]) {
      final driver = _Driver(_usb);
      final runtime = CompositeWebRuntime(
          ble: () => driver, usb: () => driver, serial: () => driver);
      final states = <bool>[];
      final active = Completer<void>();
      final watch = runtime.watchDiscoveryState(Transport.usb).listen((state) {
        states.add(state);
        if (state) active.complete();
      });
      await Future<void>.delayed(Duration.zero);
      final result = runtime.discover(transport: Transport.usb).toList();
      await active.future;
      if (failScan) {
        final expected = expectLater(result, throwsStateError);
        driver.events.addError(StateError('monitor failed'));
        await expected;
      } else {
        await driver.close();
        expect(await result, isEmpty);
      }
      await driver.close();
      await Future<void>.delayed(Duration.zero);
      expect(states, [false, true, false]);
      expect(await runtime.isDiscovering(Transport.usb), isFalse);
      await watch.cancel();
    }
  });

  test(
      'passive BLE and device snapshots do not start a search; absent paths report unsupported',
      () async {
    final driver = _Driver(_usb);
    addTearDown(driver.close);
    ALLBlueRuntime unavailable() =>
        throw const ALLBlueUnsupportedException('No host API');
    final runtime = CompositeWebRuntime(
        ble: () => driver, usb: unavailable, serial: unavailable);
    await runtime.devices(transport: Transport.ble);
    final passive = runtime.discover(transport: Transport.ble).listen((_) {});
    await Future<void>.delayed(Duration.zero);
    expect(await runtime.isDiscovering(Transport.ble), isFalse);
    await passive.cancel();
    for (final unsupported in [
      Transport.classic,
      Transport.net,
      Transport.usb,
      Transport.serial
    ]) {
      await expectLater(runtime.isDiscovering(unsupported),
          throwsA(isA<ALLBlueUnsupportedException>()));
      await expectLater(runtime.watchDiscoveryState(unsupported),
          emitsError(isA<ALLBlueUnsupportedException>()));
    }
    final absent = CompositeWebRuntime(
        ble: unavailable, usb: unavailable, serial: unavailable);
    await expectLater(absent.isDiscovering(Transport.all),
        throwsA(isA<ALLBlueUnsupportedException>()));
  });
}
