import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/allblue_web.dart';

import '../ble_transport.dart';
import '../wasm/ble_wasm_abi.dart';
import '../wasm/ble_wasm_channel.dart';
import 'ble_web_driver.dart';

part 'ble_web_advertisement.dart';
part 'ble_web_chooser.dart';
part 'ble_web_gatt.dart';

@JS('WebAssembly')
external _JsWebAssembly get _webAssembly;

@JS('Number')
external int _jsToNumber(JSAny? value);

@JS('navigator')
external _JsNavigator? get _navigator;

extension type _JsWebAssembly._(JSObject _) implements JSObject {
  external JSPromise<_JsWasmInstantiateResult> instantiate(
    JSUint8Array bytes, [
    JSObject? importObject,
  ]);
}

extension type _JsWasmInstantiateResult._(JSObject _) implements JSObject {
  external _JsWasmInstance get instance;
}

extension type _JsWasmInstance._(JSObject _) implements JSObject {
  external _JsWasmExports get exports;
}

extension type _JsWasmMemory._(JSObject _) implements JSObject {
  external JSArrayBuffer get buffer;
}

extension type _JsWasmExports._(JSObject _) implements JSObject {
  external _JsWasmMemory get memory;

  @JS('allblue_wasm_abi_version')
  external int allblueWasmAbiVersion();
  @JS('allblue_wasm_alloc')
  external int allblueWasmAlloc(int len);
  @JS('allblue_wasm_dealloc')
  external void allblueWasmDealloc(int ptr, int len);
  @JS('allblue_wasm_engine_new')
  external int allblueWasmEngineNew(int ringCapacity, int writeMode);
  @JS('allblue_wasm_engine_free')
  external void allblueWasmEngineFree(int engine);
  @JS('allblue_wasm_set_override_chunk_size')
  external void allblueWasmSetOverrideChunkSize(int engine, int size);
  @JS('allblue_wasm_set_write_ready')
  external void allblueWasmSetWriteReady(int engine, int ready);
  @JS('allblue_wasm_set_max_packet_size')
  external void allblueWasmSetMaxPacketSize(int engine, int maxPacketSize);
  @JS('allblue_wasm_set_disconnected')
  external void allblueWasmSetDisconnected(int engine);
  @JS('allblue_wasm_state')
  external int allblueWasmState(int engine);
  @JS('allblue_wasm_push_inbound_data')
  external void allblueWasmPushInboundData(int engine, int ptr, int len);
  @JS('allblue_wasm_push_flow_control')
  external void allblueWasmPushFlowControl(int engine, int ptr, int len);
  @JS('allblue_wasm_configure_custom_flow')
  external void allblueWasmConfigureCustomFlow(
    int engine,
    int initialCredits,
    int initialMtu,
  );
  @JS('allblue_wasm_clear_custom_flow')
  external void allblueWasmClearCustomFlow(int engine);
  @JS('allblue_wasm_apply_custom_flow_delta')
  external void allblueWasmApplyCustomFlowDelta(
    int engine,
    int creditDelta,
    int newMtu,
  );
  @JS('allblue_wasm_plan_next_write_slice')
  external int allblueWasmPlanNextWriteSlice(
    int engine,
    int totalPayloadLen,
    int currentOffset,
    int modeOverride,
    int outStartPtr,
    int outEndPtr,
  );
  @JS('allblue_wasm_consume_write_slice')
  external void allblueWasmConsumeWriteSlice(int engine);
  @JS('allblue_wasm_refund_write_credit')
  external int allblueWasmRefundWriteCredit(int engine);
  @JS('allblue_wasm_try_read')
  external int allblueWasmTryRead(int engine, int outPtr, int outCap);
  @JS('allblue_wasm_clear_read_buffer')
  external void allblueWasmClearReadBuffer(int engine);
  @JS('allblue_wasm_buffered_len')
  external int allblueWasmBufferedLen(int engine);
  @JS('allblue_wasm_dropped_inbound_bytes')
  external JSAny? allblueWasmDroppedInboundBytes(int engine);
  @JS('allblue_wasm_open_watcher')
  external int allblueWasmOpenWatcher(int engine, int capacity);
  @JS('allblue_wasm_watcher_try_read')
  external int allblueWasmWatcherTryRead(
    int engine,
    int watcherId,
    int outPtr,
    int outCap,
  );
  @JS('allblue_wasm_watcher_buffered_len')
  external int allblueWasmWatcherBufferedLen(int engine, int watcherId);
  @JS('allblue_wasm_close_watcher')
  external void allblueWasmCloseWatcher(int engine, int watcherId);
}

/// Instantiates `allblue_wasm.wasm` bytes and binds all 26 linear-memory exports.
Future<BleWasmAbi> loadBleWasmAbi(Uint8List wasmBytes) async {
  final result = await _webAssembly.instantiate(wasmBytes.toJS).toDart;
  final abi = _JsBleWasmAbi(result.instance.exports);
  final version = abi.allblueWasmAbiVersion();
  if (version != kBleWasmAbiVersion) {
    throw ALLBlueInternalException(
      'Expected allblue_wasm ABI v$kBleWasmAbiVersion, got v$version',
    );
  }
  return abi;
}

/// Creates a browser `navigator.bluetooth` + `allblue_wasm.wasm` driver.
BleWebDriver createBrowserBleWebDriver(BleWasmAbi wasm) {
  return BleWebDriver(wasm: wasm, host: _BrowserBleHostAdapter());
}

final class _JsBleWasmAbi implements BleWasmAbi {
  _JsBleWasmAbi(this._exports);

  final _JsWasmExports _exports;

  Uint8List _memView() => _exports.memory.buffer.toDart.asUint8List();

  @override
  Uint8List readMemory(int ptr, int len) {
    if (len <= 0) {
      return Uint8List(0);
    }
    return Uint8List.fromList(
        Uint8List.sublistView(_memView(), ptr, ptr + len));
  }

  @override
  void writeMemory(int ptr, Uint8List data) {
    if (data.isEmpty) {
      return;
    }
    _memView().setRange(ptr, ptr + data.length, data);
  }

  @override
  int readU32(int ptr) {
    return ByteData.sublistView(_memView()).getUint32(ptr, Endian.little);
  }

  @override
  int allblueWasmAbiVersion() => _exports.allblueWasmAbiVersion();
  @override
  int allblueWasmAlloc(int len) => _exports.allblueWasmAlloc(len);
  @override
  void allblueWasmDealloc(int ptr, int len) =>
      _exports.allblueWasmDealloc(ptr, len);
  @override
  int allblueWasmEngineNew(int ringCapacity, int writeMode) =>
      _exports.allblueWasmEngineNew(ringCapacity, writeMode);
  @override
  void allblueWasmEngineFree(int engine) =>
      _exports.allblueWasmEngineFree(engine);
  @override
  void allblueWasmSetOverrideChunkSize(int engine, int overrideChunkSize) =>
      _exports.allblueWasmSetOverrideChunkSize(engine, overrideChunkSize);
  @override
  void allblueWasmSetWriteReady(int engine, int ready) =>
      _exports.allblueWasmSetWriteReady(engine, ready);
  @override
  void allblueWasmSetMaxPacketSize(int engine, int maxPacketSize) =>
      _exports.allblueWasmSetMaxPacketSize(engine, maxPacketSize);
  @override
  void allblueWasmSetDisconnected(int engine) =>
      _exports.allblueWasmSetDisconnected(engine);
  @override
  int allblueWasmState(int engine) => _exports.allblueWasmState(engine);
  @override
  void allblueWasmPushInboundData(int engine, int ptr, int len) =>
      _exports.allblueWasmPushInboundData(engine, ptr, len);
  @override
  void allblueWasmPushFlowControl(int engine, int ptr, int len) =>
      _exports.allblueWasmPushFlowControl(engine, ptr, len);
  @override
  void allblueWasmConfigureCustomFlow(
    int engine,
    int initialCredits,
    int initialMtu,
  ) =>
      _exports.allblueWasmConfigureCustomFlow(
        engine,
        initialCredits,
        initialMtu,
      );
  @override
  void allblueWasmClearCustomFlow(int engine) =>
      _exports.allblueWasmClearCustomFlow(engine);
  @override
  void allblueWasmApplyCustomFlowDelta(
    int engine,
    int creditDelta,
    int newMtu,
  ) =>
      _exports.allblueWasmApplyCustomFlowDelta(engine, creditDelta, newMtu);
  @override
  int allblueWasmPlanNextWriteSlice(
    int engine,
    int totalPayloadLen,
    int currentOffset,
    int modeOverride,
    int outStartPtr,
    int outEndPtr,
  ) =>
      _exports.allblueWasmPlanNextWriteSlice(
        engine,
        totalPayloadLen,
        currentOffset,
        modeOverride,
        outStartPtr,
        outEndPtr,
      );
  @override
  void allblueWasmConsumeWriteSlice(int engine) =>
      _exports.allblueWasmConsumeWriteSlice(engine);
  @override
  int allblueWasmRefundWriteCredit(int engine) =>
      _exports.allblueWasmRefundWriteCredit(engine);
  @override
  int allblueWasmTryRead(int engine, int outPtr, int outCap) =>
      _exports.allblueWasmTryRead(engine, outPtr, outCap);
  @override
  void allblueWasmClearReadBuffer(int engine) =>
      _exports.allblueWasmClearReadBuffer(engine);
  @override
  int allblueWasmBufferedLen(int engine) =>
      _exports.allblueWasmBufferedLen(engine);
  @override
  int allblueWasmDroppedInboundBytes(int engine) =>
      _jsToNumber(_exports.allblueWasmDroppedInboundBytes(engine));
  @override
  int allblueWasmOpenWatcher(int engine, int capacity) =>
      _exports.allblueWasmOpenWatcher(engine, capacity);
  @override
  int allblueWasmWatcherTryRead(
    int engine,
    int watcherId,
    int outPtr,
    int outCap,
  ) =>
      _exports.allblueWasmWatcherTryRead(engine, watcherId, outPtr, outCap);
  @override
  int allblueWasmWatcherBufferedLen(int engine, int watcherId) =>
      _exports.allblueWasmWatcherBufferedLen(engine, watcherId);
  @override
  void allblueWasmCloseWatcher(int engine, int watcherId) =>
      _exports.allblueWasmCloseWatcher(engine, watcherId);
}

extension type _JsNavigator._(JSObject _) implements JSObject {
  external _JsBluetooth? get bluetooth;
}

extension type _JsBluetooth._(JSObject _) implements JSObject {
  external JSPromise<JSArray<_JsBluetoothDevice>>? getDevices();
  external JSPromise<_JsBluetoothDevice> requestDevice(JSObject options);
}

extension type _JsBluetoothDevice._(JSObject _) implements JSObject {
  external JSPromise<JSAny?> watchAdvertisements(JSObject options);
  external String get id;
  external String? get name;
  external _JsBluetoothRemoteGattServer? get gatt;
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}

extension type _JsBluetoothRemoteGattServer._(JSObject _) implements JSObject {
  external bool get connected;
  external JSPromise<_JsBluetoothRemoteGattServer> connect();
  external void disconnect();
  external JSPromise<JSArray<_JsBluetoothRemoteGattService>> getPrimaryServices(
      [String service]);
  external JSPromise<_JsBluetoothRemoteGattService> getPrimaryService(
    String serviceUuid,
  );
}

extension type _JsBluetoothRemoteGattService._(JSObject _) implements JSObject {
  external String get uuid;
  external JSPromise<JSArray<_JsBluetoothRemoteGattCharacteristic>>
      getCharacteristics([String characteristic]);
  external JSPromise<_JsBluetoothRemoteGattCharacteristic> getCharacteristic(
    String characteristicUuid,
  );
}

extension type _JsBluetoothRemoteGattCharacteristic._(JSObject _)
    implements JSObject {
  external String get uuid;
  external _Properties get properties;
  external JSPromise<JSDataView> readValue();
  external JSDataView? get value;
  external JSPromise<JSAny?> writeValueWithResponse(JSUint8Array value);
  external JSPromise<JSAny?> writeValueWithoutResponse(JSUint8Array value);
  external JSPromise<_JsBluetoothRemoteGattCharacteristic> startNotifications();
  external JSPromise<_JsBluetoothRemoteGattCharacteristic> stopNotifications();
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}

extension type _JsEvent._(JSObject _) implements JSObject {
  external JSObject? get target;
}

Uint8List _viewBytes(JSDataView view) {
  final d = view.toDart;
  return Uint8List.fromList(
    d.buffer.asUint8List(d.offsetInBytes, d.lengthInBytes),
  );
}

final class _BrowserBleHostAdapter
    implements BleWebHostAdapter, BleWebTrackedAdvertisementSource {
  final Map<String, ALLBlueDevice> _advertisements = {};
  @override
  Stream<ALLBlueDevice> watchAdvertisements() =>
      _advertisementStream(_requireBluetooth(), _advertisements);

  @override
  Stream<ALLBlueDevice> watchAdvertisementsWithActivity(void Function() Function() begin) =>
      _advertisementStream(_requireBluetooth(), _advertisements, begin: begin);

  _JsBluetooth _requireBluetooth() {
    final bt = _navigator?.bluetooth;
    if (bt == null) {
      throw const ALLBlueUnsupportedException(
        'Web Bluetooth (navigator.bluetooth) is unavailable in this browser.',
      );
    }
    return bt;
  }

  @override
  Future<List<ALLBlueDevice>> getDevices() async {
    final bt = _requireBluetooth();
    if (!bt.has('getDevices')) {
      return const <ALLBlueDevice>[];
    }
    final promise = bt.getDevices();
    if (promise == null) {
      return const <ALLBlueDevice>[];
    }
    final jsDevices = (await promise.toALLBlueFuture).toDart;
    final out = <ALLBlueDevice>[];
    for (final dev in jsDevices) {
      out.add(
        _advertisements[dev.id] ??
            ALLBlueDevice(
              id: dev.id,
              name: dev.name,
              transport: Transport.ble,
              detail: const BleDetail(rssi: 0, connectable: true),
            ),
      );
    }
    return out;
  }

  @override
  Future<BleWebGattAdapter> connect(BleEndpoint endpoint) async {
    final device = await _chooseDevice(_requireBluetooth(), endpoint);
    final gatt = device.gatt;
    if (gatt == null) {
      throw const ALLBlueUnsupportedException(
        'Selected Web Bluetooth device does not expose a GATT server.',
      );
    }
    return withSelectedWebDevice(device, () async {
      final server = await acquireWebDevice(() => gatt.connect(), timeout: endpoint.connectTimeout);
      _BrowserBleGattAdapter? adapter;
      try {
        HostOpenScope.current?.check();
        final picked = endpoint.profileCandidates.isEmpty
            ? await _legacyProfile(server, endpoint)
            : await _pickCandidate(server, endpoint);
        final (service, write, notify, flow) = picked;
        final response = _writeProperty(write, endpoint.writeWithResponse);
        if (response == null) {
          throw const ALLBlueUnsupportedException(
              'Selected characteristic lacks the requested write property');
        }
        final defaultMode = service.uuid == BleGattProfileUuids.ivtService &&
                flow?.uuid == BleGattProfileUuids.ivtFlow
            ? WriteMode.ivtFf03
            : WriteMode.chunked;
        adapter = _BrowserBleGattAdapter(
            device: device,
            server: server,
            writeChar: write,
            notifyChar: notify,
            flowChar: flow,
            writeWithResponse: response,
            profile: BleProfileInfo(
                serviceUuid: service.uuid,
                writeUuid: write.uuid,
                notifyUuid: notify?.uuid,
                flowUuid: flow?.uuid,
                writeWithResponse: response,
                writeMode: endpoint.writeMode == WriteMode.defaultMode
                    ? defaultMode
                    : endpoint.writeMode));
        await adapter.start();
        return adapter;
      } catch (_) {
        if (adapter != null) {
          await adapter.close();
        } else if (server.connected) {
          server.disconnect();
        }
        rethrow;
      }
    });
  }

  Future<_Selection> _legacyProfile(
      _JsBluetoothRemoteGattServer server, BleEndpoint endpoint) async {
    final (serviceUuid, writeUuid, notifyUuid, flowUuid) =
        _resolveProfileUuids(endpoint);
    final service = await server.getPrimaryService(serviceUuid).toALLBlueFuture;
    final writeChar =
        await service.getCharacteristic(writeUuid).toALLBlueFuture;
    _JsBluetoothRemoteGattCharacteristic? notifyChar;
    if (notifyUuid != null) {
      notifyChar = await service.getCharacteristic(notifyUuid).toALLBlueFuture;
    }
    _JsBluetoothRemoteGattCharacteristic? flowChar;
    if (flowUuid != null) {
      try {
        flowChar = await service.getCharacteristic(flowUuid).toALLBlueFuture;
      } on Object {
        flowChar = null;
      }
    }
    return (service, writeChar, notifyChar, flowChar);
  }

  (String, String, String?, String?) _resolveProfileUuids(BleEndpoint ep) {
    return switch (ep.profile) {
      BleProfile.ivtFf00 => (
          BleGattProfileUuids.ivtService,
          BleGattProfileUuids.ivtWrite,
          BleGattProfileUuids.ivtNotify,
          BleGattProfileUuids.ivtFlow,
        ),
      BleProfile.fscUart => (
          BleGattProfileUuids.fscService,
          BleGattProfileUuids.fscWrite,
          BleGattProfileUuids.fscNotify,
          null,
        ),
      BleProfile.custom => (
          ep.serviceUuid ?? BleGattProfileUuids.nusService,
          ep.writeUuid ?? BleGattProfileUuids.nusWrite,
          ep.notifyUuid,
          ep.flowUuid,
        ),
      BleProfile.auto => (
          ep.serviceUuid ?? BleGattProfileUuids.ivtService,
          ep.writeUuid ?? BleGattProfileUuids.ivtWrite,
          ep.notifyUuid ?? BleGattProfileUuids.ivtNotify,
          ep.flowUuid ?? BleGattProfileUuids.ivtFlow,
        ),
    };
  }
}

final class _BrowserBleGattAdapter
    implements BleWebGattFlowSupport, BleWebGattOperations {
  _BrowserBleGattAdapter({
    required _JsBluetoothDevice device,
    required _JsBluetoothRemoteGattServer server,
    required _JsBluetoothRemoteGattCharacteristic writeChar,
    required _JsBluetoothRemoteGattCharacteristic? notifyChar,
    required _JsBluetoothRemoteGattCharacteristic? flowChar,
    required bool writeWithResponse,
    required this.profile,
  })  : _device = device,
        _server = server,
        _writeChar = writeChar,
        _notifyChar = notifyChar,
        _flowChar = flowChar,
        _writeWithResponse = writeWithResponse;

  final _JsBluetoothDevice _device;
  final _JsBluetoothRemoteGattServer _server;
  final _JsBluetoothRemoteGattCharacteristic _writeChar;
  final _JsBluetoothRemoteGattCharacteristic? _notifyChar;
  final _JsBluetoothRemoteGattCharacteristic? _flowChar;

  @override
  bool get hasFlowCharacteristic => _flowChar != null;
  final bool _writeWithResponse;
  @override
  final BleProfileInfo profile;

  @override
  Future<Uint8List> readValue(String uuid, String? service) =>
      _readGatt(_server, uuid, service);

  final StreamController<Uint8List> _notifications =
      StreamController<Uint8List>.broadcast();
  final StreamController<Uint8List> _flowNotifications =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();

  JSFunction? _notifyListener;
  JSFunction? _flowListener;
  JSFunction? _disconnectListener;

  Future<void> start() async {
    void onDisconnect(_JsEvent _) {
      if (!_disconnects.isClosed) {
        _disconnects.add(null);
      }
    }

    _disconnectListener = onDisconnect.toJS;
    _device.addEventListener('gattserverdisconnected', _disconnectListener!);

    final notify = _notifyChar;
    if (notify != null) {
      void onNotify(_JsEvent event) {
        final target = event.target as _JsBluetoothRemoteGattCharacteristic?;
        final value = target?.value;
        if (value != null && !_notifications.isClosed) {
          _notifications.add(_viewBytes(value));
        }
      }

      _notifyListener = onNotify.toJS;
      notify.addEventListener('characteristicvaluechanged', _notifyListener!);
      await notify.startNotifications().toALLBlueFuture;
    }

    final flow = _flowChar;
    if (flow != null) {
      void onFlow(_JsEvent event) {
        final target = event.target as _JsBluetoothRemoteGattCharacteristic?;
        final value = target?.value;
        if (value != null && !_flowNotifications.isClosed) {
          _flowNotifications.add(_viewBytes(value));
        }
      }

      _flowListener = onFlow.toJS;
      flow.addEventListener('characteristicvaluechanged', _flowListener!);
      await flow.startNotifications().toALLBlueFuture;
    }
  }

  @override
  int get maxPacketSize => 20;

  @override
  Future<void> sendFrame(Uint8List frame) async {
    if (_writeWithResponse) {
      await _writeChar.writeValueWithResponse(frame.toJS).toALLBlueFuture;
    } else {
      await _writeChar.writeValueWithoutResponse(frame.toJS).toALLBlueFuture;
    }
  }

  @override
  Stream<Uint8List> get notifications => _notifications.stream;

  @override
  Stream<Uint8List> get flowNotifications => _flowNotifications.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    if (_disconnectListener != null) {
      _device.removeEventListener(
        'gattserverdisconnected',
        _disconnectListener!,
      );
      _disconnectListener = null;
    }
    final notify = _notifyChar;
    if (notify != null && _notifyListener != null) {
      notify.removeEventListener(
          'characteristicvaluechanged', _notifyListener!);
      _notifyListener = null;
      try {
        await notify.stopNotifications().toALLBlueFuture;
      } on Object {
        // Ignore teardown errors when already disconnected.
      }
    }
    final flow = _flowChar;
    if (flow != null && _flowListener != null) {
      flow.removeEventListener('characteristicvaluechanged', _flowListener!);
      _flowListener = null;
      try {
        await flow.stopNotifications().toALLBlueFuture;
      } on Object {
        // Ignore teardown errors when already disconnected.
      }
    }
    if (_server.connected) {
      _server.disconnect();
    }
    await _notifications.close();
    await _flowNotifications.close();
    await _disconnects.close();
  }
}
