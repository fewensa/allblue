import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/allblue_web.dart';

import '../wasm/usb_wasm_abi.dart';
import 'usb_web_driver.dart';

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
Future<UsbWasmAbi> loadUsbWasmAbi(Uint8List wasmBytes) async {
  final result = await _webAssembly.instantiate(wasmBytes.toJS).toDart;
  final abi = _JsUsbWasmAbi(result.instance.exports);
  final version = abi.allblueWasmAbiVersion();
  if (version != kUsbWasmAbiVersion) {
    throw ALLBlueInternalException(
      'Expected allblue_wasm ABI v$kUsbWasmAbiVersion, got v$version',
    );
  }
  return abi;
}

/// Creates a browser `navigator.usb` + `allblue_wasm.wasm` driver.
UsbWebDriver createBrowserUsbWebDriver(UsbWasmAbi wasm) {
  return UsbWebDriver(wasm: wasm, host: _BrowserUsbHostAdapter());
}

final class _JsUsbWasmAbi implements UsbWasmAbi {
  _JsUsbWasmAbi(this._exports);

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
  external _JsUsb? get usb;
}

extension type _JsUsb._(JSObject _) implements JSObject {
  external JSPromise<JSArray<_JsUsbDevice>> getDevices();
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}

extension type _JsUsbConnectionEvent._(JSObject _) implements JSObject {
  external _JsUsbDevice get device;
}

extension type _JsUsbDevice._(JSObject _) implements JSObject {
  external int get vendorId;
  external int get productId;
  external String? get serialNumber;
  external String? get productName;
  external bool get opened;
  external _JsUsbConfiguration? get configuration;
  external JSPromise<JSAny?> open();
  external JSPromise<JSAny?> close();
  external JSPromise<JSAny?> selectConfiguration(int configurationValue);
  external JSPromise<JSAny?> claimInterface(int interfaceNumber);
  external JSPromise<JSAny?> releaseInterface(int interfaceNumber);
  external JSPromise<_JsUsbInTransferResult> transferIn(
    int endpointNumber,
    int length,
  );
  external JSPromise<_OutResult> transferOut(
      int endpointNumber, JSUint8Array data);
}

extension type _OutResult(JSObject _) implements JSObject {
  external String get status;
  external int get bytesWritten;
}

extension type _JsUsbConfiguration._(JSObject _) implements JSObject {
  external JSArray<_JsUsbInterface> get interfaces;
}

extension type _JsUsbInterface._(JSObject _) implements JSObject {
  external int get interfaceNumber;
  external _JsUsbAlternateInterface get alternate;
}

extension type _JsUsbAlternateInterface._(JSObject _) implements JSObject {
  external JSArray<_JsUsbEndpoint> get endpoints;
}

extension type _JsUsbEndpoint._(JSObject _) implements JSObject {
  external int get endpointNumber;
  external String get direction;
  external String get type;
  external int get packetSize;
}

extension type _JsUsbInTransferResult._(JSObject _) implements JSObject {
  external String get status;
  external JSDataView? get data;
}

ALLBlueDevice _toUsbDevice(_JsUsbDevice dev) {
  final id = 'webusb:${dev.vendorId.toRadixString(16)}:'
      '${dev.productId.toRadixString(16)}:${dev.serialNumber ?? ''}';
  return ALLBlueDevice(
    id: id,
    name: dev.productName,
    transport: Transport.usb,
    detail: UsbDetail(
      vid: dev.vendorId,
      pid: dev.productId,
      serialNumber: dev.serialNumber,
    ),
  );
}

final class _BrowserUsbHostAdapter implements UsbWebHostAdapter {
  _JsUsb _requireUsb() {
    final usb = _navigator?.usb;
    if (usb == null) {
      throw const ALLBlueUnsupportedException(
        'WebUSB (navigator.usb) is unavailable in this browser context.',
      );
    }
    return usb;
  }

  @override
  Future<List<ALLBlueDevice>> getDevices() async {
    final usb = _requireUsb();
    final list = (await usb.getDevices().toALLBlueFuture).toDart;
    return list.map(_toUsbDevice).toList(growable: false);
  }

  @override
  Stream<ALLBlueDevice> watchConnections() {
    final usb = _requireUsb();
    final controller = StreamController<ALLBlueDevice>();
    JSFunction? listener;
    controller.onListen = () {
      void onConnect(_JsUsbConnectionEvent event) {
        if (!controller.isClosed) {
          controller.add(_toUsbDevice(event.device));
        }
      }

      listener = onConnect.toJS;
      usb.addEventListener('connect', listener!);
    };
    controller.onCancel = () {
      if (listener != null) {
        usb.removeEventListener('connect', listener!);
        listener = null;
      }
      unawaited(controller.close());
    };
    return controller.stream;
  }

  @override
  Future<UsbWebDeviceAdapter> openDevice(UsbEndpoint endpoint) async {
    final usb = _requireUsb();
    final list = (await usb.getDevices().toALLBlueFuture).toDart;
    _JsUsbDevice? match;
    for (final dev in list) {
      if (dev.vendorId == endpoint.vid &&
          dev.productId == endpoint.pid &&
          (endpoint.serialNumber == null ||
              dev.serialNumber == endpoint.serialNumber)) {
        match = dev;
        break;
      }
    }
    if (match == null) {
      throw ALLBlueNotFoundException(
        'WebUSB device not found (VID=0x${endpoint.vid.toRadixString(16)}, '
        'PID=0x${endpoint.pid.toRadixString(16)})',
      );
    }
    final device = match;
    return withSelectedWebDevice(device, () async {
      final openedHere = !device.opened;
      if (openedHere) {
        await acquireWebDevice(() => device.open(), timeout: endpoint.openTimeout);
      }
      final ifaceNum = endpoint.interfaceNumber ?? 0;
      var claimed = false;
      try {
        HostOpenScope.current?.check();
        if (device.configuration == null) {
          await device.selectConfiguration(1).toALLBlueFuture;
        }
        await device.claimInterface(ifaceNum).toALLBlueFuture;
        claimed = true;

        var inEp = endpoint.inEndpoint ?? 0;
        var outEp = endpoint.outEndpoint ?? 0;
        var maxPacket = 64;
        final cfg = device.configuration;
        if (cfg != null) {
          for (final iface in cfg.interfaces.toDart) {
            if (iface.interfaceNumber == ifaceNum) {
              for (final ep in iface.alternate.endpoints.toDart) {
                if (ep.type == 'bulk') {
                  if (ep.direction == 'in' && inEp == 0) {
                    inEp = ep.endpointNumber;
                  } else if (ep.direction == 'out' && outEp == 0) {
                    outEp = ep.endpointNumber;
                    if (ep.packetSize > 0) {
                      maxPacket = ep.packetSize;
                    }
                  }
                }
              }
            }
          }
        }
        final adapter = _BrowserUsbDeviceAdapter(
          device: device,
          interfaceNumber: ifaceNum,
          inEndpoint: inEp,
          outEndpoint: outEp,
          maxPacketSize: maxPacket,
        );
        adapter.startReadLoop();
        return adapter;
      } catch (_) {
        try {
          if (claimed) await device.releaseInterface(ifaceNum).toALLBlueFuture;
        } finally {
          if (openedHere) await device.close().toALLBlueFuture;
        }
        rethrow;
      }
    });
  }
}

final class _BrowserUsbDeviceAdapter
    implements UsbWebDeviceAdapter, DisconnectReasonSource, FrameWriteDriver {
  _BrowserUsbDeviceAdapter({
    required _JsUsbDevice device,
    required int interfaceNumber,
    required int inEndpoint,
    required int outEndpoint,
    required this.maxPacketSize,
  })  : _device = device,
        _interfaceNumber = interfaceNumber,
        _inEndpoint = inEndpoint,
        _outEndpoint = outEndpoint;

  final _JsUsbDevice _device;
  final int _interfaceNumber;
  final int _inEndpoint;
  final int _outEndpoint;

  @override
  final int maxPacketSize;

  final StreamController<Uint8List> _bulkIn =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();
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

  void startReadLoop() {
    _onRemoval = ((_JsUsbConnectionEvent event) {
      if (event.device == _device) {
        _disconnect(const DisconnectReason(DisconnectKind.deviceRemoved));
      }
    }).toJS;
    _navigator?.usb?.addEventListener('disconnect', _onRemoval);
    if (_inEndpoint <= 0) {
      return;
    }
    unawaited(_pumpBulkIn());
  }

  Future<void> _pumpBulkIn() async {
    while (!_closed) {
      try {
        final res = await _device
            .transferIn(_inEndpoint, maxPacketSize)
            .toALLBlueFuture;
        if (_closed) {
          return;
        }
        final data = res.data;
        if (res.status == 'ok' && data != null && !_bulkIn.isClosed) {
          final d = data.toDart;
          _bulkIn.add(
            Uint8List.fromList(
              d.buffer.asUint8List(d.offsetInBytes, d.lengthInBytes),
            ),
          );
        }
      } on Object catch (error) {
        _disconnect(DisconnectReason(DisconnectKind.transportError,
            message: error.toString()));
        return;
      }
    }
  }

  @override
  Future<void> transferOut(Uint8List frame) async {
    await sendTrackedFrame(frame, () {});
  }

  @override
  WriteConfirmation get confirmation => WriteConfirmation.osAccepted;
  @override
  Future<int> sendTrackedFrame(
      Uint8List frame, void Function() submitted) async {
    if (_outEndpoint <= 0) {
      throw const ALLBlueUnsupportedException('USB bulk OUT endpoint missing');
    }
    final pending = _device.transferOut(_outEndpoint, frame.toJS);
    submitted();
    final result = await pending.toALLBlueFuture;
    if (result.status != 'ok') {
      throw FrameWriteFailure(result.bytesWritten,
          ALLBlueIoException('USB transfer: ${result.status}'));
    }
    return result.bytesWritten;
  }

  @override
  Stream<Uint8List> get bulkInStream => _bulkIn.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    _navigator?.usb?.removeEventListener('disconnect', _onRemoval);
    try {
      await _device.releaseInterface(_interfaceNumber).toALLBlueFuture;
    } on Object {
      // Ignore interface release error during teardown.
    }
    if (_device.opened) {
      try {
        await _device.close().toALLBlueFuture;
      } on Object {
        // Ignore close errors during teardown.
      }
    }
    await _bulkIn.close();
    await _disconnects.close();
  }
}
