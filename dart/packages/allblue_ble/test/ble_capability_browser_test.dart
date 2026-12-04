@TestOn('browser')
library;

import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

@JS('navigator')
external JSObject get _navigator;
@JS('Object.defineProperty')
external void _define(JSObject obj, String key, JSObject descriptor);
@JS('Object.getOwnPropertyDescriptor')
external JSObject? _descriptor(JSObject obj, String key);
@JS('EventTarget')
extension type _Target._(JSObject _) implements JSObject {
  external factory _Target();
  external void dispatchEvent(_Event e);
}
@JS('Event')
extension type _Event._(JSObject _) implements JSObject {
  external factory _Event(String name);
}
void install(String key, JSObject? value) {
  final old = _descriptor(_navigator, key);
  _define(
      _navigator,
      key,
      JSObject()
        ..['configurable'] = true.toJS
        ..['value'] = value);
  addTearDown(() {
    if (old == null) {
      _navigator.delete(key.toJS);
    } else {
      _define(_navigator, key, old);
    }
  });
}

String uuid(String short) =>
    '0000${short.toLowerCase()}-0000-1000-8000-00805f9b34fb';

@JS('Map')
extension type _Map._(JSObject _) implements JSObject {
  external factory _Map();
  external void set(JSAny key, JSAny value);
}
void main() {
  test('permission change watcher is passive and detaches on cancel', () async {
    final status = JSObject()..['state'] = 'prompt'.toJS;
    JSFunction? listener;
    status['addEventListener'] =
        ((String name, JSFunction f) => listener = f).toJS;
    status['removeEventListener'] = ((String name, JSFunction f) {
      expect(identical(f, listener), isTrue);
      listener = null;
    }).toJS;
    install('bluetooth', JSObject());
    install(
        'permissions',
        JSObject()
          ..['query'] = ((JSObject d) => Future.value(status).toJS).toJS);
    expect(await ALLBlueBle.adapterState(), BleAdapterState.unknown);
    final states = StreamIterator(ALLBlueBle.watchAdapterState());
    expect(await states.moveNext(), true);
    expect(states.current, BleAdapterState.unknown);
    status['state'] = 'denied'.toJS;
    listener!.callAsFunction(null, JSObject());
    expect(await states.moveNext(), true);
    expect(states.current, BleAdapterState.unauthorized);
    await states.cancel();
    expect(listener, isNull);
  });
  test('missing browser Bluetooth reports unsupported', () async {
    install('bluetooth', null);
    install('permissions', null);
    expect(await ALLBlueBle.adapterState(), BleAdapterState.unsupported);
  });
  test('advertisement events copy visible map entries and abort observation',
      () async {
    final device = _Target()
      ..['id'] = 'opaque'.toJS
      ..['name'] = 'Stored sensor'.toJS;
    JSObject? signal;
    device['watchAdvertisements'] = ((JSObject options) {
      signal = options['signal'] as JSObject;
      return Future.value(JSObject()).toJS;
    }).toJS;
    install(
        'bluetooth',
        JSObject()
          ..['getDevices'] = (() => Future.value([device].toJS).toJS).toJS);
    ALLBlue.registerRuntime(createBrowserBleWebDriver(BleInMemoryWasmAbi()));
    addTearDown(() => ALLBlue.registerRuntime(null));
    final it = StreamIterator(ALLBlue.discover(transport: Transport.ble));
    expect(await it.moveNext(), true);
    expect((it.current.detail as BleDetail).localName, isNull);
    final raw = Uint8List.fromList([0, 128]);
    final event = _Event('advertisementreceived')
      ..['name'] = 'Tag 17'.toJS
      ..['txPower'] = (-9).toJS;
    event['manufacturerData'] = _Map()
      ..set(4660.toJS, ByteData.sublistView(raw).toJS);
    event['serviceData'] = _Map()
      ..set('180f'.toJS, ByteData.sublistView(raw).toJS);
    device.dispatchEvent(event);
    raw.fillRange(0, 2, 17);
    expect(await it.moveNext(), true);
    final detail = it.current.detail as BleDetail;
    expect(
        [it.current.name, detail.localName, detail.address, detail.txPowerDbm],
        ['Stored sensor', 'Tag 17', null, -9]);
    expect(detail.manufacturerData.single.$2, [0, 128]);
    expect(detail.serviceData.single.$2, [0, 128]);
    await it.cancel();
    expect((signal!['aborted'] as JSBoolean).toDart, true);
  });
  test(
      'Web GATT matches actual characteristics, reads once and rejects ambiguous targets',
      () async {
    var reads = 0;
    var stalled = false;
    final value = ByteData(512)..setUint8(511, 0xab);
    final frames = <List<int>>[];
    final times = <Duration>[];
    final clock = Stopwatch()..start();
    _Target characteristic(String id,
        {bool write = false, bool notify = false, bool command = false}) {
      final c = _Target()..['uuid'] = uuid(id).toJS;
      c['properties'] = {
        'read': true,
        'write': write,
        'notify': notify,
        'indicate': false,
        'writeWithoutResponse': command
      }.jsify();
      c['readValue'] = (() {
        reads++;
        return (stalled
                ? Completer<JSDataView>().future
                : Future.value(value.toJS))
            .toJS;
      }).toJS;
      c['writeValueWithResponse'] = ((JSUint8Array bytes) {
        times.add(clock.elapsed);
        frames.add(bytes.toDart.toList());
        return Future.value(JSObject()).toJS;
      }).toJS;
      c['writeValueWithoutResponse'] = c['writeValueWithResponse'];
      c['startNotifications'] =
          c['stopNotifications'] = (() => Future.value(c).toJS).toJS;
      return c;
    }

    JSObject service(String id, List<_Target> chars) => JSObject()
      ..['uuid'] = uuid(id).toJS
      ..['getCharacteristics'] = (() => Future.value(chars.toJS).toJS).toJS;
    final services = [
      service('fff0', [
        characteristic('fff1', write: true),
        characteristic('fff2', notify: true),
        characteristic('fff3', command: true),
        characteristic('180f')
      ]),
      service('ffe0', [characteristic('180f')])
    ];
    final server = JSObject()..['connected'] = true.toJS;
    server['connect'] = (() => Future.value(server).toJS).toJS;
    server['disconnect'] = (() {
      server['connected'] = false.toJS;
    }).toJS;
    server['getPrimaryServices'] =
        (() => Future.value(services.toJS).toJS).toJS;
    final device = _Target()
      ..['id'] = 'opaque'.toJS
      ..['gatt'] = server;
    install(
        'bluetooth',
        JSObject()
          ..['getDevices'] = (() => Future.value([device].toJS).toJS).toJS);
    ALLBlue.registerRuntime(createBrowserBleWebDriver(BleInMemoryWasmAbi()));
    addTearDown(() => ALLBlue.registerRuntime(null));
    final endpoint = BleEndpoint(
        deviceId: 'opaque',
        interChunkDelay: const Duration(milliseconds: 8),
        profileCandidates: const [
          BleProfileCandidate(
              service: BleUuidMatch.exact('ff00'),
              write: BleUuidMatch.exact('ff02')),
          BleProfileCandidate(
              service: BleUuidMatch.prefix('0000fff0-'),
              write: BleUuidMatch.pattern('0000fff1-*'),
              notify: BleUuidMatch.exact('fff2'))
        ]);
    final channel = await ALLBlue.open(endpoint);
    addTearDown(channel.close);
    expect(channel, isA<BleChannel>());
    final ble = channel as BleChannel;
    final profile = await ble.profileInfo();
    expect([
      profile.serviceUuid,
      profile.writeUuid,
      profile.notifyUuid,
      profile.writeWithResponse
    ], [
      uuid('fff0'),
      uuid('fff1'),
      uuid('fff2'),
      true
    ]);
    expect((await ble.mtu()).attMtu, isNull);
    expect((await ble.watchMtu().first).effectivePayload, 20);
    await expectLater(ble.readCharacteristic('180f'),
        throwsA(isA<ALLBlueInvalidArgException>()));
    await expectLater(ble.readCharacteristic('180f', serviceUuid: 'dead'),
        throwsA(isA<ALLBlueNotFoundException>()));
    final bytes = await ble.readCharacteristic('180f', serviceUuid: 'fff0');
    expect(bytes.length, 512);
    expect(bytes.last, 0xab);
    expect(reads, 1);
    stalled = true;
    await expectLater(
        ble.readCharacteristic('180f',
            serviceUuid: 'fff0', timeout: const Duration(milliseconds: 8)),
        throwsA(isA<ALLBlueTimeoutException>()));
    expect(reads, 2);
    await ble.write(Uint8List(42));
    expect(frames.map((a) => a.length), [20, 20, 2]);
    for (var i = 1; i < times.length; i++) {
      // Dart's browser timers have millisecond resolution.
      expect((times[i] - times[i - 1]).inMilliseconds, greaterThanOrEqualTo(7));
    }
    var callbacks = 0;
    final pending = channel.writeCharacteristicReport(
        Uint8List.fromList([0xde]),
        characteristicUuid: 'fff3',
        withResponse: false,
        onSubmitted: () => callbacks++);
    await channel.cancelWrites();
    expect((await pending).outcome, WriteOutcome.cancelled);
    final tracked = await channel.writeCharacteristicReport(
        Uint8List.fromList([1, 2]),
        characteristicUuid: 'fff3',
        withResponse: false,
        onSubmitted: () => callbacks++);
    expect([tracked.confirmation, tracked.confirmedBytes],
        [WriteConfirmation.osAccepted, 2]);
    final ack = await channel.writeCharacteristicReport(Uint8List.fromList([3]),
        characteristicUuid: 'fff1',
        withResponse: true,
        onSubmitted: () => callbacks++);
    expect(ack.confirmation, WriteConfirmation.peerAcknowledged);
    expect(callbacks, 2);
    expect(frames.sublist(3), [
      [1, 2],
      [3]
    ]);
    final unsupported = await channel.writeCharacteristicReport(Uint8List(1),
        characteristicUuid: 'fff3', withResponse: true);
    expect(unsupported.error, isA<ALLBlueUnsupportedException>());
    final missing = await channel.writeCharacteristicReport(Uint8List(1),
        characteristicUuid: 'ffe2');
    expect(missing.error, isA<ALLBlueNotFoundException>());
    await channel.close();
    services.add(services.first);
    await expectLater(
        ALLBlue.open(endpoint), throwsA(isA<ALLBlueInvalidArgException>()));
  });
}
