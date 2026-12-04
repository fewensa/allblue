@TestOn('browser')
library;

import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:test/test.dart';

@JS('navigator')
external JSObject get _navigator;
@JS('Object.defineProperty')
external void _define(JSObject obj, String key, JSObject descriptor);
@JS('Object.getOwnPropertyDescriptor')
external JSObject? _descriptor(JSObject obj, String key);

@JS('fetch')
external JSPromise<_Response> _fetch(String url);

extension type _Response(JSObject _) implements JSObject {
  external JSPromise<JSArrayBuffer> arrayBuffer();
}

final class _Port
    implements BleWebGattAdapter, UsbWebDeviceAdapter, SerialWebPortAdapter {
  final frames = <Uint8List>[];
  @override
  int get maxPacketSize => 64;
  @override
  Stream<void> get disconnects => const Stream.empty();
  @override
  Stream<Uint8List> get flowNotifications => const Stream.empty();
  @override
  Stream<Uint8List> get notifications => const Stream.empty();
  @override
  Stream<Uint8List> get bulkInStream => const Stream.empty();
  @override
  Stream<Uint8List> get readableChunks => const Stream.empty();
  @override
  Future<void> transferOut(Uint8List frame) async => frames.add(frame);
  @override
  Future<void> sendFrame(Uint8List frame) async => frames.add(frame);
  @override
  Future<void> writeChunk(Uint8List frame) async => frames.add(frame);
  @override
  Future<void> close() async {}
}

final class _Host
    implements BleWebHostAdapter, UsbWebHostAdapter, SerialWebHostAdapter {
  _Host(this.device);
  final ALLBlueDevice device;
  final port = _Port();
  final connections = StreamController<ALLBlueDevice>.broadcast();
  Future<void> close() => connections.close();
  @override
  Future<List<ALLBlueDevice>> getDevices() async => [device];
  @override
  Future<List<ALLBlueDevice>> getPorts() => getDevices();
  @override
  Stream<ALLBlueDevice> watchConnections() => connections.stream;
  @override
  Future<BleWebGattAdapter> connect(BleEndpoint endpoint) async => port;
  @override
  Future<UsbWebDeviceAdapter> openDevice(UsbEndpoint endpoint) async => port;
  @override
  Future<SerialWebPortAdapter> openPort(SerialEndpoint endpoint) async => port;
}

void main() {
  test('umbrella discovers granted devices using the bundled WASM by default',
      () async {
    final previous = _descriptor(_navigator, 'bluetooth');
    final bluetooth = JSObject();
    bluetooth['getDevices'] = (() => Future.value([
          {'id': 'paired', 'name': 'Printer'}.jsify()
        ].toJS)
            .toJS).toJS;
    _define(_navigator, 'bluetooth',
        {'configurable': true, 'value': bluetooth}.jsify() as JSObject);
    addTearDown(() {
      if (previous == null) {
        _navigator.delete('bluetooth'.toJS);
      } else {
        _define(_navigator, 'bluetooth', previous);
      }
    });
    final devices = await ALLBlue.devices(transport: Transport.ble);
    expect(devices.single.id, 'paired');
    expect((await ALLBlueBle.devices()).single.name, 'Printer');
  });

  test('explicit Classic operations fail before WASM is loaded', () async {
    const endpoint = ClassicEndpoint(deviceId: 'classic');
    final unsupported = isA<ALLBlueUnsupportedException>()
        .having((e) => e.code, 'code', ErrorCode.unsupported);
    await expectLater(ALLBlue.open(endpoint), throwsA(unsupported));
    await expectLater(
        ALLBlue.devices(transport: Transport.classic), throwsA(unsupported));
    await expectLater(ALLBlue.discover(transport: Transport.classic),
        emitsError(unsupported));
  });

  test('BLE activity starts on advertisement acknowledgement and stops on last cancellation', () async {
    final old = _descriptor(_navigator, 'bluetooth');
    final bt = JSObject();
    final device = JSObject();
    final accepted = Completer<JSObject>();
    int starts = 0, stops = 0;
    device['id'] = 'authorized'.toJS;
    device['addEventListener'] = ((JSString kind, JSFunction cb) {}).toJS;
    device['removeEventListener'] = ((JSString kind, JSFunction cb) { stops++; }).toJS;
    device['watchAdvertisements'] = ((JSObject options) { starts++; return accepted.future.toJS; }).toJS;
    bt['getDevices'] = (() => Future.value([device].toJS).toJS).toJS;
    _define(_navigator, 'bluetooth', {'configurable': true, 'value': bt}.jsify() as JSObject);
    addTearDown(() {
      if (old == null) {
        _navigator.delete('bluetooth'.toJS);
      } else {
        _define(_navigator, 'bluetooth', old);
      }
      ALLBlueWeb.configure();
    });
    ALLBlueWeb.configure();
    final state = StreamIterator(ALLBlue.watchDiscoveryState());
    addTearDown(state.cancel);
    expect(await state.moveNext(), isTrue);
    expect(state.current, isFalse);
    final found = Completer<void>();
    final first = ALLBlue.discover(transport: Transport.ble).listen((_) => found.complete());
    addTearDown(first.cancel);
    await found.future;
    expect(await ALLBlue.isDiscovering(Transport.ble), isFalse);
    final second = ALLBlue.discover(transport: Transport.ble).listen((_) {});
    addTearDown(second.cancel);
    accepted.complete(JSObject());
    expect(await state.moveNext(), isTrue);
    expect(state.current, isTrue);
    await first.cancel();
    expect(starts, 1);
    expect(stops, 0);
    expect(await ALLBlue.isDiscovering(Transport.ble), isTrue);
    await second.cancel();
    expect(await state.moveNext(), isTrue);
    expect(state.current, isFalse);
    expect(stops, 1);
  });

  test('WebUSB installs a single browser listener and removes it after last cancellation', () async {
    final previous = _descriptor(_navigator, 'usb');
    final usb = JSObject();
    int starts = 0, stops = 0;
    usb['addEventListener'] = ((JSString type, JSFunction callback) { starts++; }).toJS;
    usb['removeEventListener'] = ((JSString type, JSFunction callback) { stops++; }).toJS;
    _define(_navigator, 'usb', {'configurable': true, 'value': usb}.jsify() as JSObject);
    addTearDown(() {
      if (previous == null) {
        _navigator.delete('usb'.toJS);
      } else {
        _define(_navigator, 'usb', previous);
      }
      ALLBlueWeb.configure();
    });
    ALLBlueWeb.configure();
    final state = StreamIterator(ALLBlue.watchDiscoveryState(transport: Transport.usb));
    addTearDown(state.cancel);
    expect(await state.moveNext(), isTrue);
    expect(state.current, isFalse);
    expect(starts, 0);
    final first = ALLBlue.discover(transport: Transport.usb).listen((_) {});
    addTearDown(first.cancel);
    expect(await state.moveNext(), isTrue);
    expect(state.current, isTrue);
    final second = ALLBlue.discover(transport: Transport.usb).listen((_) {});
    addTearDown(second.cancel);
    await Future<void>.delayed(Duration.zero);
    await first.cancel();
    expect(starts, 1);
    expect(stops, 0);
    expect(await ALLBlue.isDiscovering(Transport.usb), isTrue);
    await second.cancel();
    expect(await state.moveNext(), isTrue);
    expect(state.current, isFalse);
    expect(stops, 1);
  });

  test('real WASM routes each endpoint and merges snapshots and live streams',
      () async {
    final response =
        await _fetch('packages/allblue/wasm/allblue_wasm.wasm').toDart;
    final bytes = (await response.arrayBuffer().toDart).toDart.asUint8List();
    final hosts = [
      _Host(const ALLBlueDevice(
          id: 'ble',
          name: null,
          transport: Transport.ble,
          detail: BleDetail(rssi: 0, connectable: true))),
      _Host(const ALLBlueDevice(
          id: 'usb',
          name: null,
          transport: Transport.usb,
          detail: UsbDetail(vid: 1, pid: 2))),
      _Host(const ALLBlueDevice(
          id: 'serial',
          name: null,
          transport: Transport.serial,
          detail: SerialDetail(path: 'port'))),
    ];
    ALLBlueWeb.configure(
        wasmModule: bytes,
        bleHost: hosts[0],
        usbHost: hosts[1],
        serialHost: hosts[2]);
    addTearDown(() async {
      ALLBlueWeb.configure();
      for (final host in hosts) {
        await host.close();
      }
    });
    final devices = await ALLBlue.devices();
    expect(devices, hosts.map((host) => host.device));
    expect(await ALLBlue.devices(filter: (dev) => dev.id == 'usb'),
        [hosts[1].device]);
    for (final host in hosts) {
      expect(await ALLBlue.devices(transport: host.device.transport),
          [host.device]);
      final channel = await ALLBlue.open(host.device.toEndpoint());
      final frame = Uint8List.fromList([42]);
      await channel.setCustomFlow(CustomFlowConfig(
        initialCredits: 1,
        parsePacket: (_) => const FlowDecision(),
      ));
      await channel.write(frame, mode: WriteMode.customFlow);
      await channel.setCustomFlow(null);
      await expectLater(channel.write(frame, mode: WriteMode.customFlow),
          throwsA(isA<ALLBlueUnsupportedException>()));
      await channel.write(frame, mode: WriteMode.singlePacket);
      expect(host.port.frames, [frame, frame]);
      await channel.close();
    }

    final seen = <String>[];
    final first = Completer<void>();
    final all = Completer<void>();
    final sub = ALLBlue.discover().listen((device) {
      seen.add(device.id);
      if (seen.length == 1) first.complete();
      if (seen.length == 3) all.complete();
    });
    await first.future;
    for (final host in hosts.skip(1)) {
      expect(host.connections.hasListener, isTrue);
      host.connections.add(host.device);
    }
    await all.future;
    expect(seen, unorderedEquals(['ble', 'usb', 'serial']));
    await sub.cancel();
    expect(hosts.any((h) => h.connections.hasListener), isFalse);
  });
}
