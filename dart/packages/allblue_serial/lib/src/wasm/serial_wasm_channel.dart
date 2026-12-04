import 'dart:async';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

import 'serial_wasm_abi.dart';

/// Low-level Web Serial stream writer driven by [SerialWasmChannel].
abstract interface class SerialWebFrameDriver {
  int get maxPacketSize;

  Future<void> writeChunk(Uint8List chunk);

  Future<void> close();
}

/// Unified 11-member [ALLBlueChannel] for Web Serial backed by `allblue_wasm.wasm`.
final class SerialWasmChannel
    implements DisconnectReasonChannel, WriteReportingChannel {
  SerialWasmChannel({
    required SerialWasmAbi wasm,
    required SerialWebFrameDriver driver,
    this.trackedDriver,
    int ringCapacity = 0,
    WriteMode writeMode = WriteMode.chunked,
  })  : _wasm = wasm,
        _driver = driver {
    final abiVersion = _wasm.allblueWasmAbiVersion();
    if (abiVersion != kSerialWasmAbiVersion) {
      throw ALLBlueInternalException(
        'Incompatible allblue_wasm ABI version: expected $kSerialWasmAbiVersion, '
        'got $abiVersion',
      );
    }
    _engine = _wasm.allblueWasmEngineNew(ringCapacity, writeMode.code);
    if (_engine == 0) {
      throw const ALLBlueInternalException(
        'allblue_wasm_engine_new returned null',
      );
    }
    _maxPacketSize = driver.maxPacketSize > 0 ? driver.maxPacketSize : 1024;
    _wasm.allblueWasmSetMaxPacketSize(_engine, _maxPacketSize);
  }

  final SerialWasmAbi _wasm;
  final SerialWebFrameDriver _driver;
  int _engine = 0;
  int _maxPacketSize = 1024;
  CustomFlowConfig? _customFlow;
  DisconnectReason? _reason;
  @override
  DisconnectReason? get disconnectReason => _reason;

  bool _closed = false;
  Future<void>? _closeFuture;
  final FrameWriteDriver? trackedDriver;
  final _writes = ChannelWriteQueue();

  final List<Completer<void>> _readWaiters = <Completer<void>>[];
  final List<Completer<void>> _writeWaiters = <Completer<void>>[];
  final Map<int, StreamController<Uint8List>> _watchers =
      <int, StreamController<Uint8List>>{};
  final StreamController<ConnectionState> _stateController =
      StreamController<ConnectionState>.broadcast();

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

  void pushFlowControl(Uint8List packet) {
    if (_closed || _engine == 0 || packet.isEmpty) {
      return;
    }
    final ptr = _wasm.allblueWasmAlloc(packet.length);
    try {
      _wasm.writeMemory(ptr, packet);
      _wasm.allblueWasmPushFlowControl(_engine, ptr, packet.length);
    } finally {
      _wasm.allblueWasmDealloc(ptr, packet.length);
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

  void setWriteReady(bool ready) {
    if (_closed || _engine == 0) {
      return;
    }
    _wasm.allblueWasmSetWriteReady(_engine, ready ? 1 : 0);
    if (ready) {
      _wakeAll(_writeWaiters);
    }
  }

  void notifyDisconnected(
      [DisconnectReason reason =
          const DisconnectReason(DisconnectKind.unknown)]) {
    if (_closed || _engine == 0 || _reason != null) {
      return;
    }
    _reason = reason;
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
    return raw < 0
        ? ConnectionState.disconnected
        : ConnectionState.fromCode(raw);
  }

  @override
  int get maxPacketSize => _closed ? 0 : _maxPacketSize;

  @override
  Future<void> write(
    Uint8List data, {
    WriteMode mode = WriteMode.defaultMode,
  }) {
    return writeReport(data, mode: mode).then((r) => r.throwIfFailed());
  }

  @override
  Future<WriteReport> writeReport(Uint8List data,
          {WriteMode mode = WriteMode.defaultMode,
          void Function()? onSubmitted}) =>
      _writes.run(data, (bytes, p) => _writeSerialized(bytes, mode, p),
          confirmation:
              trackedDriver?.confirmation ?? WriteConfirmation.driverAccepted,
          observesSubmission: trackedDriver != null,
          onSubmitted: onSubmitted);

  @override
  Future<void> cancelWrites() async {
    _writes.cancel();
    _wakeAll(_writeWaiters);
  }

  Future<void> _writeSerialized(
      Uint8List data, WriteMode mode, WriteProgress progress) async {
    _requireOpen();
    var offset = 0;
    final slotPtr = _wasm.allblueWasmAlloc(8);
    try {
      while (true) {
        progress.check();
        if (_closed || _engine == 0) {
          throw const ALLBlueDisconnectedException('Serial channel is closed');
        }
        final step = _wasm.allblueWasmPlanNextWriteSlice(
          _engine,
          data.length,
          offset,
          mode.code,
          slotPtr,
          slotPtr + 4,
        );
        if (step == SerialWasmStep.done) {
          return;
        }
        if (step < 0) {
          throw ALLBlueException.fromStatus(
            step,
            'WASM write planner returned status $step',
          );
        }
        if (step == SerialWasmStep.waitBackpressure ||
            step == SerialWasmStep.waitCredit) {
          final waiter = Completer<void>();
          _writeWaiters.add(waiter);
          await waiter.future;
          continue;
        }
        if (step == SerialWasmStep.sendSlice) {
          final start = _wasm.readU32(slotPtr);
          final end = _wasm.readU32(slotPtr + 4);
          final slice =
              Uint8List.fromList(Uint8List.sublistView(data, start, end));
          try {
            await progress.sendFrame(slice, trackedDriver, _driver.writeChunk);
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
    if (maxBytes < 0 || timeout.isNegative) {
      throw const ALLBlueInvalidArgException(
        'maxBytes and timeout must be non-negative',
      );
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
        throw const ALLBlueDisconnectedException(
          'Serial channel is disconnected',
        );
      }
      final remaining = deadline.difference(DateTime.now());
      if (remaining <= Duration.zero) {
        throw const ALLBlueTimeoutException(
          'Timed out reading Serial channel',
        );
      }
      await _waitReadable(remaining);
    }
  }

  @override
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  }) async {
    if (length < 0 || timeout.isNegative) {
      throw const ALLBlueInvalidArgException(
        'length and timeout must be non-negative',
      );
    }
    if (length == 0) {
      _requireOpen();
      return Uint8List(0);
    }
    final deadline = DateTime.now().add(timeout);
    final builder = BytesBuilder(copy: false);
    while (builder.length < length) {
      final chunk = _tryReadSync(length - builder.length);
      if (chunk.isNotEmpty) {
        builder.add(chunk);
        continue;
      }
      if (_closed || state == ConnectionState.disconnected) {
        throw const ALLBlueDisconnectedException(
          'Serial channel is disconnected',
        );
      }
      final remaining = deadline.difference(DateTime.now());
      if (remaining <= Duration.zero) {
        throw const ALLBlueTimeoutException(
          'Timed out reading exact bytes from Serial channel',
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
    return maxBytes == 0 ? Uint8List(0) : _tryReadSync(maxBytes);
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
    final id = _wasm.allblueWasmOpenWatcher(_engine, queueCapacity);
    if (id == 0) {
      return const Stream<Uint8List>.empty();
    }
    late final StreamController<Uint8List> controller;
    controller = StreamController<Uint8List>(
      onListen: () => _drainWatcher(id, controller),
      onCancel: () {
        _watchers.remove(id);
        if (!_closed && _engine != 0) {
          _wasm.allblueWasmCloseWatcher(_engine, id);
        }
        if (!controller.isClosed) {
          unawaited(controller.close());
        }
      },
    );
    _watchers[id] = controller;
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

  @override
  Future<void> close() => _closeFuture ??= _performClose();

  Future<void> _performClose() async {
    if (_closed) {
      return;
    }
    final firstClose = _reason == null;
    _reason ??= const DisconnectReason(DisconnectKind.localClose);
    _closed = true;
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
    if (_closed || _engine == 0) {
      throw const ALLBlueDisconnectedException('Serial channel is closed');
    }
  }

  Uint8List _tryReadSync(int maxBytes) {
    final available = _wasm.allblueWasmBufferedLen(_engine);
    if (available == 0) {
      return Uint8List(0);
    }
    final cap = available < maxBytes ? available : maxBytes;
    final outPtr = _wasm.allblueWasmAlloc(cap);
    try {
      final read = _wasm.allblueWasmTryRead(_engine, outPtr, cap);
      return read == 0 ? Uint8List(0) : _wasm.readMemory(outPtr, read);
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
      _drainWatcher(entry.key, entry.value);
    }
  }

  void _drainWatcher(int id, StreamController<Uint8List> controller) {
    if (_closed ||
        _engine == 0 ||
        controller.isClosed ||
        !controller.hasListener) {
      return;
    }
    while (!_closed && _engine != 0 && !controller.isClosed) {
      final buffered = _wasm.allblueWasmWatcherBufferedLen(_engine, id);
      if (buffered == 0) {
        return;
      }
      final cap = buffered < 4096 ? buffered : 4096;
      final outPtr = _wasm.allblueWasmAlloc(cap);
      try {
        final read = _wasm.allblueWasmWatcherTryRead(_engine, id, outPtr, cap);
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
