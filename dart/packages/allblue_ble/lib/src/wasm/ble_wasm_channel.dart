import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

import 'ble_wasm_abi.dart';

/// Low-level Web frame transport hooks driven by [BleWasmChannel].
abstract interface class BleWebFrameDriver {
  int get maxPacketSize;

  Future<void> sendFrame(Uint8List frame);

  Future<void> close();
}

abstract interface class BleWebGattOperations {
  Future<Uint8List> readValue(String uuid, String? service);
  BleProfileInfo get profile;
}

/// Unified 11-member [ALLBlueChannel] backed by `allblue_wasm.wasm`
/// (`WasmChannelEngine` linear-memory ABI) and a Web transport frame driver.
final class BleWasmChannel implements DisconnectReasonChannel, BleChannel {
  BleWasmChannel({
    required BleWasmAbi wasm,
    required BleWebFrameDriver driver,
    int ringCapacity = 0,
    this.writeMode = WriteMode.chunked,
    this.overrideChunkSize = 0,
    this.interChunkDelay = Duration.zero,
    this.writeStallTimeout,
    this.ivtFallbackOnCreditTimeout = false,
    this.gatt,
    CustomFlowConfig? initialCustomFlow,
  })  : _wasm = wasm,
        _driver = driver {
    final abiVersion = _wasm.allblueWasmAbiVersion();
    if (abiVersion != kBleWasmAbiVersion) {
      throw ALLBlueInternalException(
        'Incompatible allblue_wasm ABI version: expected $kBleWasmAbiVersion, '
        'got $abiVersion',
      );
    }
    _engine = _wasm.allblueWasmEngineNew(ringCapacity, writeMode.code);
    if (_engine == 0) {
      throw const ALLBlueInternalException(
        'allblue_wasm_engine_new returned null',
      );
    }
    _maxPacketSize = driver.maxPacketSize > 0 ? driver.maxPacketSize : 20;
    _wasm.allblueWasmSetMaxPacketSize(_engine, _maxPacketSize);
    if (overrideChunkSize > 0) {
      _wasm.allblueWasmSetOverrideChunkSize(_engine, overrideChunkSize);
    }
    if (initialCustomFlow != null) {
      _customFlow = initialCustomFlow;
      _wasm.allblueWasmConfigureCustomFlow(
        _engine,
        initialCustomFlow.initialCredits,
        initialCustomFlow.initialMtu,
      );
    }
  }

  final WriteMode writeMode;
  final int overrideChunkSize;
  final Duration interChunkDelay;
  final Duration? writeStallTimeout;
  final bool ivtFallbackOnCreditTimeout;
  final BleWebGattOperations? gatt;

  int? _peerLimit;
  final _limits = StreamController<BleMtu>.broadcast(sync: true);
  Completer<void>? _pacing;
  BleMtu get _snapshot {
    var effective = _maxPacketSize;
    if (overrideChunkSize > 0) {
      effective = math.min(effective, overrideChunkSize);
    }
    if (_peerLimit != null && writeMode == WriteMode.ivtFf03) {
      effective = math.min(effective, _peerLimit!);
    }
    // Web Bluetooth exposes neither the negotiated ATT MTU nor a host payload query.
    return BleMtu(peerLimit: _peerLimit, effectivePayload: effective);
  }

  @override
  Future<BleMtu> mtu() async {
    _requireOpen();
    return _snapshot;
  }

  @override
  Stream<BleMtu> watchMtu() {
    late StreamController<BleMtu> controller;
    StreamSubscription<BleMtu>? subscription;
    controller = StreamController(
        onListen: () {
          if (_closed || _reason != null) {
            unawaited(controller.close());
            return;
          }
          subscription =
              _limits.stream.listen(controller.add, onDone: controller.close);
          controller.add(_snapshot);
        },
        onCancel: () => subscription?.cancel());
    return controller.stream;
  }

  @override
  Future<BleProfileInfo> profileInfo() async {
    _requireOpen();
    return gatt?.profile ??
        (throw const ALLBlueUnsupportedException(
            'Profile not reported by adapter'));
  }

  @override
  Future<Uint8List> readCharacteristic(String characteristicUuid,
      {String? serviceUuid,
      Duration timeout = const Duration(seconds: 2)}) async {
    _requireOpen();
    if (timeout.isNegative) throw ArgumentError.value(timeout, 'timeout');
    final ops = gatt;
    if (ops == null) {
      throw const ALLBlueUnsupportedException('GATT reads unavailable');
    }
    final value = await ops.readValue(characteristicUuid, serviceUuid).timeout(
        timeout,
        onTimeout: () =>
            throw const ALLBlueTimeoutException('GATT read timed out'));
    _requireOpen();
    return value;
  }

  final BleWasmAbi _wasm;
  final BleWebFrameDriver _driver;
  int _engine = 0;
  int _maxPacketSize = 20;
  CustomFlowConfig? _customFlow;
  DisconnectReason? _reason;
  @override
  DisconnectReason? get disconnectReason => _reason;

  bool _closed = false;
  Future<void>? _closeFuture;
  Future<void> _writeTail = Future<void>.value();

  final List<Completer<void>> _readWaiters = <Completer<void>>[];
  final List<Completer<void>> _writeWaiters = <Completer<void>>[];
  final Map<int, StreamController<Uint8List>> _watchers =
      <int, StreamController<Uint8List>>{};
  final StreamController<ConnectionState> _stateController =
      StreamController<ConnectionState>.broadcast();

  /// Total unread bytes currently buffered in Track B.
  int get bufferedLen =>
      _closed || _engine == 0 ? 0 : _wasm.allblueWasmBufferedLen(_engine);

  /// Cumulative bytes evicted from Track B due to `DropOldest` overflow.
  int get droppedInboundBytes => _closed || _engine == 0
      ? 0
      : _wasm.allblueWasmDroppedInboundBytes(_engine);

  /// Feeds inbound bytes into `allblue_wasm_push_inbound_data` (Broadcast-Tee).
  void pushInboundData(Uint8List bytes) {
    if (_closed || _engine == 0 || bytes.isEmpty) {
      return;
    }
    final ptr = _wasm.allblueWasmAlloc(bytes.length);
    try {
      _wasm.writeMemory(ptr, bytes);
      _wasm.allblueWasmPushInboundData(_engine, ptr, bytes.length);
    } finally {
      _wasm.allblueWasmDealloc(ptr, bytes.length);
    }
    _drainWatchers();
    _wakeAll(_readWaiters);
  }

  /// Feeds an inbound flow-control packet into both IVT FF03 and CustomFlow.
  void pushFlowControl(Uint8List packet) {
    if (_closed || _reason != null || _engine == 0 || packet.isEmpty) {
      return;
    }
    final ptr = _wasm.allblueWasmAlloc(packet.length);
    try {
      _wasm.writeMemory(ptr, packet);
      _wasm.allblueWasmPushFlowControl(_engine, ptr, packet.length);
    } finally {
      _wasm.allblueWasmDealloc(ptr, packet.length);
    }
    if (packet.length >= 3 && packet[0] == 2) {
      final size = packet[1] | (packet[2] << 8);
      if (size > 0 && size != _peerLimit) {
        _peerLimit = size;
        _limits.add(_snapshot);
      }
    }
    final flow = _customFlow;
    if (flow != null) {
      final decision = flow.parsePacket(Uint8List.fromList(packet));
      _wasm.allblueWasmApplyCustomFlowDelta(
        _engine,
        decision.creditDelta,
        decision.newMtu ?? 0,
      );
    }
    _wakeAll(_writeWaiters);
  }

  /// Updates transport write readiness (`set_write_ready`) and wakes writers.
  void setWriteReady(bool ready) {
    if (_closed || _engine == 0) {
      return;
    }
    _wasm.allblueWasmSetWriteReady(_engine, ready ? 1 : 0);
    if (ready) {
      _wakeAll(_writeWaiters);
    }
  }

  /// Updates negotiated transport maximum packet size.
  void setMaxPacketSize(int maxPacketSize) {
    if (_reason != null || _closed || _engine == 0 || maxPacketSize <= 0) {
      return;
    }
    if (maxPacketSize == _maxPacketSize) return;
    _maxPacketSize = maxPacketSize;
    _limits.add(_snapshot);
    _wasm.allblueWasmSetMaxPacketSize(_engine, maxPacketSize);
  }

  /// Marks the WASM engine disconnected and wakes pending readers/writers.
  void notifyDisconnected() {
    if (_closed || _engine == 0 || _reason != null) {
      return;
    }
    _reason = const DisconnectReason(DisconnectKind.bluetoothLinkLost);
    if (_pacing case final wait? when !wait.isCompleted) wait.complete();
    unawaited(_limits.close());
    _wasm.allblueWasmSetDisconnected(_engine);
    if (!_stateController.isClosed) {
      _stateController.add(ConnectionState.disconnected);
    }
    _wakeAll(_readWaiters);
    _wakeAll(_writeWaiters);
  }

  @override
  ConnectionState get state {
    if (_closed || _engine == 0) {
      return ConnectionState.disconnected;
    }
    final raw = _wasm.allblueWasmState(_engine);
    if (raw < 0) {
      return ConnectionState.disconnected;
    }
    return ConnectionState.fromCode(raw);
  }

  @override
  int get maxPacketSize => _closed ? 0 : _maxPacketSize;

  @override
  Future<void> write(
    Uint8List data, {
    WriteMode mode = WriteMode.defaultMode,
  }) {
    final next = _writeTail.then((_) => _writeSerialized(data, mode));
    _writeTail = next.catchError((Object _) {});
    return next;
  }

  Future<void> _writeSerialized(Uint8List data, WriteMode mode) async {
    _requireOpen();
    var offset = 0;
    var effectiveMode = mode == WriteMode.defaultMode ? writeMode : mode;
    final stall = Stopwatch()..start();
    final slotPtr = _wasm.allblueWasmAlloc(8);
    try {
      while (true) {
        if (_closed || _engine == 0) {
          throw const ALLBlueDisconnectedException('Channel is closed');
        }
        final step = _wasm.allblueWasmPlanNextWriteSlice(
          _engine,
          data.length,
          offset,
          effectiveMode.code,
          slotPtr,
          slotPtr + 4,
        );
        if (step == BleWasmStep.done) {
          return;
        }
        if (step < 0) {
          throw ALLBlueException.fromStatus(
            step,
            'WASM write planner returned status $step',
          );
        }
        if (step == BleWasmStep.waitBackpressure ||
            step == BleWasmStep.waitCredit) {
          final waiter = Completer<void>();
          _writeWaiters.add(waiter);
          try {
            final limit = writeStallTimeout;
            if (limit == null) {
              await waiter.future;
            } else {
              await waiter.future.timeout(limit - stall.elapsed);
            }
          } on TimeoutException {
            if (step == BleWasmStep.waitCredit &&
                effectiveMode == WriteMode.ivtFf03 &&
                ivtFallbackOnCreditTimeout) {
              effectiveMode = WriteMode.chunked;
              stall.reset();
            } else {
              throw const ALLBlueTimeoutException('BLE write stalled');
            }
          } finally {
            _writeWaiters.remove(waiter);
          }
          continue;
        }
        if (step == BleWasmStep.sendSlice) {
          final start = _wasm.readU32(slotPtr);
          final end = _wasm.readU32(slotPtr + 4);
          final slice =
              Uint8List.fromList(Uint8List.sublistView(data, start, end));
          try {
            await _driver.sendFrame(slice);
          } on Object {
            if (!_closed && _engine != 0) {
              _wasm.allblueWasmRefundWriteCredit(_engine);
            }
            rethrow;
          }
          if (!_closed && _engine != 0) {
            _wasm.allblueWasmConsumeWriteSlice(_engine);
          }
          offset = end;
          if (offset < data.length && interChunkDelay > Duration.zero) {
            final wait = Completer<void>();
            _pacing = wait;
            final timer = Timer(interChunkDelay, wait.complete);
            await wait.future;
            timer.cancel();
            _pacing = null;
          }
          stall.reset();
        }
      }
    } finally {
      if (_engine != 0) {
        _wasm.allblueWasmDealloc(slotPtr, 8);
      }
    }
  }

  @override
  Future<Uint8List> read({
    int maxBytes = 4096,
    Duration timeout = const Duration(seconds: 2),
  }) async {
    if (maxBytes < 0) {
      throw const ALLBlueInvalidArgException('maxBytes must be non-negative');
    }
    if (timeout.isNegative) {
      throw const ALLBlueInvalidArgException('timeout must be non-negative');
    }
    if (maxBytes == 0) {
      _requireOpen();
      return Uint8List(0);
    }
    final deadline = DateTime.now().add(timeout);
    while (true) {
      final chunk = _tryReadSync(maxBytes);
      if (chunk.isNotEmpty) {
        return chunk;
      }
      if (_closed || state == ConnectionState.disconnected) {
        throw const ALLBlueDisconnectedException('Channel is disconnected');
      }
      final remaining = deadline.difference(DateTime.now());
      if (remaining <= Duration.zero) {
        throw const ALLBlueTimeoutException('Timed out reading from channel');
      }
      await _waitReadable(remaining);
    }
  }

  @override
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  }) async {
    if (length < 0) {
      throw const ALLBlueInvalidArgException('length must be non-negative');
    }
    if (timeout.isNegative) {
      throw const ALLBlueInvalidArgException('timeout must be non-negative');
    }
    if (length == 0) {
      _requireOpen();
      return Uint8List(0);
    }
    final deadline = DateTime.now().add(timeout);
    final builder = BytesBuilder(copy: false);
    while (builder.length < length) {
      final need = length - builder.length;
      final chunk = _tryReadSync(need);
      if (chunk.isNotEmpty) {
        builder.add(chunk);
        continue;
      }
      if (_closed || state == ConnectionState.disconnected) {
        throw const ALLBlueDisconnectedException('Channel is disconnected');
      }
      final remaining = deadline.difference(DateTime.now());
      if (remaining <= Duration.zero) {
        throw const ALLBlueTimeoutException(
          'Timed out reading exact bytes from channel',
        );
      }
      await _waitReadable(remaining);
    }
    return builder.takeBytes();
  }

  @override
  Future<Uint8List> tryRead({int maxBytes = 4096}) async {
    if (maxBytes < 0) {
      throw const ALLBlueInvalidArgException('maxBytes must be non-negative');
    }
    _requireOpen();
    if (maxBytes == 0) {
      return Uint8List(0);
    }
    return _tryReadSync(maxBytes);
  }

  @override
  Future<void> clearReadBuffer() async {
    _requireOpen();
    _wasm.allblueWasmClearReadBuffer(_engine);
  }

  @override
  Stream<Uint8List> watch({int queueCapacity = 65536}) {
    if (queueCapacity <= 0) {
      return Stream<Uint8List>.error(
        const ALLBlueInvalidArgException('queueCapacity must be positive'),
      );
    }
    if (_closed || _engine == 0) {
      return const Stream<Uint8List>.empty();
    }
    final watcherId = _wasm.allblueWasmOpenWatcher(_engine, queueCapacity);
    if (watcherId == 0) {
      return const Stream<Uint8List>.empty();
    }
    late final StreamController<Uint8List> controller;
    controller = StreamController<Uint8List>(
      onListen: () => _drainSingleWatcher(watcherId, controller),
      onCancel: () {
        _watchers.remove(watcherId);
        if (!_closed && _engine != 0) {
          _wasm.allblueWasmCloseWatcher(_engine, watcherId);
        }
        if (!controller.isClosed) {
          unawaited(controller.close());
        }
      },
    );
    _watchers[watcherId] = controller;
    return controller.stream;
  }

  @override
  Stream<ConnectionState> watchState() => _stateController.stream;

  @override
  Future<void> setCustomFlow(CustomFlowConfig? config) async {
    _requireOpen();
    if (config == null) {
      _wasm.allblueWasmClearCustomFlow(_engine);
    } else {
      _wasm.allblueWasmConfigureCustomFlow(
        _engine,
        config.initialCredits,
        config.initialMtu,
      );
    }
    _customFlow = config;
    _wakeAll(_writeWaiters);
  }

  /// Uninstalls the active `CustomFlow` (`1000`) ledger.
  Future<void> clearCustomFlow() => setCustomFlow(null);

  @override
  Future<void> close() => _closeFuture ??= _performClose();

  Future<void> _performClose() async {
    if (_closed) {
      return;
    }
    final firstClose = _reason == null;
    _reason ??= const DisconnectReason(DisconnectKind.localClose);
    _closed = true;
    if (_pacing case final wait? when !wait.isCompleted) wait.complete();
    unawaited(_limits.close());
    final engine = _engine;
    if (engine != 0) {
      _wasm.allblueWasmSetDisconnected(engine);
    }
    if (!_stateController.isClosed) {
      if (firstClose) _stateController.add(ConnectionState.disconnected);
      await _stateController.close();
    }
    for (final entry in _watchers.entries.toList()) {
      if (engine != 0) {
        _wasm.allblueWasmCloseWatcher(engine, entry.key);
      }
      if (!entry.value.isClosed) {
        await entry.value.close();
      }
    }
    _watchers.clear();
    _wakeAll(_readWaiters);
    _wakeAll(_writeWaiters);
    try {
      await _driver.close();
    } finally {
      _engine = 0;
      if (engine != 0) {
        _wasm.allblueWasmEngineFree(engine);
      }
    }
  }

  void _requireOpen() {
    if (_reason != null || _closed || _engine == 0) {
      throw const ALLBlueDisconnectedException('Channel is closed');
    }
  }

  Uint8List _tryReadSync(int maxBytes) {
    if (_engine == 0 || maxBytes <= 0) {
      return Uint8List(0);
    }
    final available = _wasm.allblueWasmBufferedLen(_engine);
    if (available == 0) {
      return Uint8List(0);
    }
    final cap = available < maxBytes ? available : maxBytes;
    final outPtr = _wasm.allblueWasmAlloc(cap);
    try {
      final read = _wasm.allblueWasmTryRead(_engine, outPtr, cap);
      if (read == 0) {
        return Uint8List(0);
      }
      return _wasm.readMemory(outPtr, read);
    } finally {
      _wasm.allblueWasmDealloc(outPtr, cap);
    }
  }

  Future<void> _waitReadable(Duration remaining) async {
    final waiter = Completer<void>();
    _readWaiters.add(waiter);
    try {
      await waiter.future.timeout(remaining);
    } on TimeoutException {
      _readWaiters.remove(waiter);
    }
  }

  void _drainWatchers() {
    for (final entry in _watchers.entries.toList()) {
      _drainSingleWatcher(entry.key, entry.value);
    }
  }

  void _drainSingleWatcher(
    int watcherId,
    StreamController<Uint8List> controller,
  ) {
    if (_closed ||
        _engine == 0 ||
        controller.isClosed ||
        !controller.hasListener) {
      return;
    }
    while (!_closed && _engine != 0 && !controller.isClosed) {
      final buffered = _wasm.allblueWasmWatcherBufferedLen(_engine, watcherId);
      if (buffered == 0) {
        return;
      }
      final cap = buffered < 4096 ? buffered : 4096;
      final outPtr = _wasm.allblueWasmAlloc(cap);
      try {
        final read = _wasm.allblueWasmWatcherTryRead(
          _engine,
          watcherId,
          outPtr,
          cap,
        );
        if (read == 0) {
          return;
        }
        controller.add(_wasm.readMemory(outPtr, read));
      } finally {
        _wasm.allblueWasmDealloc(outPtr, cap);
      }
    }
  }

  static void _wakeAll(List<Completer<void>> list) {
    if (list.isEmpty) {
      return;
    }
    final active = list.toList();
    list.clear();
    for (final c in active) {
      if (!c.isCompleted) {
        c.complete();
      }
    }
  }
}
