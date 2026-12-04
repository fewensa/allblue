import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/allblue_web.dart';

import '../wasm/serial_wasm_abi.dart';
import 'serial_web_driver.dart';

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
Future<SerialWasmAbi> loadSerialWasmAbi(Uint8List wasmBytes) async {
  final result = await _webAssembly.instantiate(wasmBytes.toJS).toDart;
  final abi = _JsSerialWasmAbi(result.instance.exports);
  final version = abi.allblueWasmAbiVersion();
  if (version != kSerialWasmAbiVersion) {
    throw ALLBlueInternalException(
      'Expected allblue_wasm ABI v$kSerialWasmAbiVersion, got v$version',
    );
  }
  return abi;
}

/// Creates a browser `navigator.serial` + `allblue_wasm.wasm` driver.
SerialWebDriver createBrowserSerialWebDriver(SerialWasmAbi wasm) {
  return SerialWebDriver(wasm: wasm, host: _BrowserSerialHostAdapter());
}

final class _JsSerialWasmAbi implements SerialWasmAbi {
  _JsSerialWasmAbi(this._exports);

  final _JsWasmExports _exports;

  Uint8List _memView() => _exports.memory.buffer.toDart.asUint8List();

  @override
  Uint8List readMemory(int ptr, int len) => len <= 0
      ? Uint8List(0)
      : Uint8List.fromList(Uint8List.sublistView(_memView(), ptr, ptr + len));

  @override
  void writeMemory(int ptr, Uint8List data) {
    if (data.isEmpty) {
      return;
    }
    _memView().setRange(ptr, ptr + data.length, data);
  }

  @override
  int readU32(int ptr) =>
      ByteData.sublistView(_memView()).getUint32(ptr, Endian.little);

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
  void allblueWasmSetOverrideChunkSize(int engine, int size) =>
      _exports.allblueWasmSetOverrideChunkSize(engine, size);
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
  external _JsSerial? get serial;
}

extension type _JsSerial._(JSObject _) implements JSObject {
  external JSPromise<JSArray<_JsSerialPort>> getPorts();
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}

extension type _JsSerialPortInfo._(JSObject _) implements JSObject {
  external int? get usbVendorId;
  external int? get usbProductId;
}

extension type _JsSerialPort._(JSObject _) implements JSObject {
  external _JsSerialPortInfo getInfo();
  external _JsReadableStream? get readable;
  external _JsWritableStream? get writable;
  external JSPromise<JSAny?> open(JSObject options);
  external JSPromise<JSAny?> close();
}

extension type _JsReadableStream._(JSObject _) implements JSObject {
  external _JsReadableStreamDefaultReader getReader();
}

extension type _JsReadableStreamDefaultReader._(JSObject _)
    implements JSObject {
  external JSPromise<_JsReadResult> read();
  external JSPromise<JSAny?> cancel();
  external void releaseLock();
}

extension type _JsReadResult._(JSObject _) implements JSObject {
  external bool get done;
  external JSUint8Array? get value;
}

extension type _JsWritableStream._(JSObject _) implements JSObject {
  external _JsWritableStreamDefaultWriter getWriter();
}

extension type _JsWritableStreamDefaultWriter._(JSObject _)
    implements JSObject {
  external JSPromise<JSAny?> write(JSUint8Array chunk);
  external JSPromise<JSAny?> close();
  external void releaseLock();
}

extension type _JsEvent._(JSObject _) implements JSObject {
  external JSObject? get target;
}

String _portId(_JsSerialPort port, int index) {
  final info = port.getInfo();
  final vid = info.usbVendorId;
  final pid = info.usbProductId;
  return 'webserial:${vid?.toRadixString(16) ?? '0'}:'
      '${pid?.toRadixString(16) ?? '0'}:$index';
}

ALLBlueDevice _toSerialDevice(_JsSerialPort port, String id) {
  final info = port.getInfo();
  return ALLBlueDevice(
    id: id,
    name: id,
    transport: Transport.serial,
    detail: SerialDetail(
      path: id,
      vid: info.usbVendorId,
      pid: info.usbProductId,
    ),
  );
}

final class _BrowserSerialHostAdapter implements SerialWebHostAdapter {
  final Map<String, _JsSerialPort> _known = <String, _JsSerialPort>{};

  _JsSerial _requireSerial() {
    final serial = _navigator?.serial;
    if (serial == null) {
      throw const ALLBlueUnsupportedException(
        'Web Serial (navigator.serial) is unavailable in this browser context.',
      );
    }
    return serial;
  }

  @override
  Future<List<ALLBlueDevice>> getPorts() async {
    final serial = _requireSerial();
    final list = (await serial.getPorts().toALLBlueFuture).toDart;
    _known.clear();
    final out = <ALLBlueDevice>[];
    for (var i = 0; i < list.length; i++) {
      final port = list[i];
      final id = _portId(port, i);
      _known[id] = port;
      out.add(_toSerialDevice(port, id));
    }
    return out;
  }

  @override
  Stream<ALLBlueDevice> watchConnections() {
    final serial = _requireSerial();
    final controller = StreamController<ALLBlueDevice>();
    JSFunction? listener;
    controller.onListen = () {
      void onConnect(_JsEvent event) {
        final target = event.target as _JsSerialPort?;
        if (target != null && !controller.isClosed) {
          final id = _portId(target, _known.length);
          _known[id] = target;
          controller.add(_toSerialDevice(target, id));
        }
      }

      listener = onConnect.toJS;
      serial.addEventListener('connect', listener!);
    };
    controller.onCancel = () {
      if (listener != null) {
        serial.removeEventListener('connect', listener!);
        listener = null;
      }
      unawaited(controller.close());
    };
    return controller.stream;
  }

  @override
  Future<SerialWebPortAdapter> openPort(SerialEndpoint endpoint) async {
    var port = _known[endpoint.path];
    if (port == null) {
      await getPorts();
      port = _known[endpoint.path];
    }
    if (port == null && _known.isNotEmpty) {
      for (final candidate in _known.values) {
        final info = candidate.getInfo();
        if (endpoint.vid != null &&
            endpoint.pid != null &&
            info.usbVendorId == endpoint.vid &&
            info.usbProductId == endpoint.pid) {
          port = candidate;
          break;
        }
      }
    }
    if (port == null) {
      throw ALLBlueNotFoundException(
        'Web Serial port not found: ${endpoint.path}',
      );
    }

    final opts = JSObject();
    opts['baudRate'] = endpoint.baudRate.toJS;
    opts['dataBits'] = endpoint.dataBits.toJS;
    opts['stopBits'] = endpoint.stopBits.code.toJS;
    opts['parity'] = switch (endpoint.parity) {
      SerialParity.none => 'none'.toJS,
      SerialParity.odd => 'odd'.toJS,
      SerialParity.even => 'even'.toJS,
    };
    opts['flowControl'] =
        (endpoint.flowControl == SerialFlowControl.rtsCts ? 'hardware' : 'none')
            .toJS;

    final selected = port;
    return withSelectedWebDevice(selected, () async {
      await acquireWebDevice(() => selected.open(opts));
      try {
        HostOpenScope.current?.check();
        final adapter = _BrowserSerialPortAdapter(selected);
        adapter.startReadLoop();
        return adapter;
      } catch (_) {
        await selected.close().toALLBlueFuture;
        rethrow;
      }
    });
  }
}

final class _BrowserSerialPortAdapter
    implements SerialWebPortAdapter, DisconnectReasonSource, FrameWriteDriver {
  _BrowserSerialPortAdapter(this._port);

  final _JsSerialPort _port;
  final StreamController<Uint8List> _readable =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();
  _JsReadableStreamDefaultReader? _reader;
  bool _closed = false;
  late final JSFunction _onRemoval;
  DisconnectReason? _reason;
  @override
  DisconnectReason? get disconnectReason => _reason;

  void _disconnect(DisconnectReason reason) {
    if (_closed || _reason != null) return;
    _reason = reason;
    _disconnects.add(null);
  }

  @override
  int get maxPacketSize => 1024;

  void startReadLoop() {
    _onRemoval = ((_JsEvent event) {
      if (event.target == _port) {
        _disconnect(const DisconnectReason(DisconnectKind.deviceRemoved));
      }
    }).toJS;
    _navigator?.serial?.addEventListener('disconnect', _onRemoval);
    final stream = _port.readable;
    if (stream == null) {
      return;
    }
    _reader = stream.getReader();
    unawaited(_pumpReader());
  }

  Future<void> _pumpReader() async {
    final reader = _reader;
    if (reader == null) {
      return;
    }
    try {
      while (!_closed) {
        final res = await reader.read().toALLBlueFuture;
        if (res.done || _closed) {
          break;
        }
        final value = res.value;
        if (value != null && !_readable.isClosed) {
          _readable.add(Uint8List.fromList(value.toDart));
        }
      }
    } on Object catch (error) {
      _disconnect(DisconnectReason(DisconnectKind.transportError,
          message: error.toString()));
    } finally {
      try {
        reader.releaseLock();
      } on Object {
        // Reader may already be released on close.
      }
      _reader = null;
    }
  }

  @override
  Future<void> writeChunk(Uint8List frame) async {
    await sendTrackedFrame(frame, () {});
  }

  @override
  WriteConfirmation get confirmation => WriteConfirmation.osAccepted;
  @override
  Future<int> sendTrackedFrame(
      Uint8List frame, void Function() submitted) async {
    final writable = _port.writable;
    if (writable == null) {
      throw const ALLBlueDisconnectedException('Serial port is not writable');
    }
    final writer = writable.getWriter();
    try {
      final pending = writer.write(frame.toJS);
      submitted();
      await pending.toALLBlueFuture;
      return frame.length;
    } finally {
      writer.releaseLock();
    }
  }

  @override
  Stream<Uint8List> get readableChunks => _readable.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    _navigator?.serial?.removeEventListener('disconnect', _onRemoval);
    final reader = _reader;
    if (reader != null) {
      try {
        await reader.cancel().toALLBlueFuture;
      } on Object {
        // Ignore reader cancellation errors on teardown.
      }
    }
    try {
      await _port.close().toALLBlueFuture;
    } on Object {
      // Ignore port close errors on teardown.
    }
    await _readable.close();
    await _disconnects.close();
  }
}
