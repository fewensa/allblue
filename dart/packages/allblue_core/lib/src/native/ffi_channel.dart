import 'dart:async';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../ble_channel.dart';
import '../channel.dart';
import '../connection_state.dart';
import '../exception.dart';
import '../net_info.dart';
import '../write_mode.dart';
import '../write_report.dart';
import 'bindings.dart';
import 'ble_observer.dart';
import 'ble_operations.dart';
import 'custom_flow_bridge.dart';
import 'library_loader.dart';
import 'net_info.dart';
import 'packet_watcher.dart';
import 'watcher_doorbell.dart';
import 'worker_isolate.dart';
import 'write_report.dart';

part 'ffi_ble_channel.dart';

/// Optional lifecycle hooks used by [CustomLoopbackChannel] so custom vtable
/// callbacks always execute on their owning driver Isolate.
final class CustomChannelHooks {
  const CustomChannelHooks({
    required this.maxPacketSize,
    required this.write,
    required this.report,
    required this.onBeforeClose,
    required this.onReleaseChannel,
  });

  final int Function() maxPacketSize;
  final Future<void> Function(Uint8List data, int writeMode) write;
  final Future<Object?> Function(List<Object>) report;
  final Future<void> Function() onBeforeClose;
  final Future<void> Function() onReleaseChannel;
}

/// Native `dart:ffi` implementation of the 11-member [ALLBlueChannel] contract.
final class FfiALLBlueChannel
    implements
        ALLBluePacketChannel,
        BleCharacteristicChannel,
        NetInfoChannel,
        WriteReportingChannel,
        DisconnectReasonChannel,
        Finalizable {
  FfiALLBlueChannel._({
    required Pointer<AllblueChannel> channel,
    required this.tcp,
    CustomFlowBridge? initialCustomFlow,
    CustomChannelHooks? customHooks,
  })  : _channel = channel,
        _customFlow = initialCustomFlow,
        _customHooks = customHooks {
    if (customHooks == null) {
      _finalizer.attach(this, channel.cast<Void>(), detach: this);
    }
    netInfo = tcp ? readNetInfo(channel) : null;
    initialCustomFlow?.bind(channel);
  }

  /// Wraps a newly opened native `allblue_channel_t*` handle.
  factory FfiALLBlueChannel.fromAddress(
    int address, {
    bool tcp = false,
    bool ble = false,
    CustomFlowBridge? initialCustomFlow,
    CustomChannelHooks? customHooks,
  }) {
    final ptr = Pointer<AllblueChannel>.fromAddress(address);
    if (ptr == nullptr) {
      throw const ALLBlueInternalException('Native channel handle is null');
    }
    if (ble) {
      return _FfiBleChannel(
          channel: ptr, tcp: false, initialCustomFlow: initialCustomFlow);
    }
    return FfiALLBlueChannel._(
      channel: ptr,
      tcp: tcp,
      initialCustomFlow: initialCustomFlow,
      customHooks: customHooks,
    );
  }

  @override
  late final NetInfo? netInfo;

  static final NativeFinalizer _finalizer = NativeFinalizer(
    AllblueNativeLibrary.instance.bindings.channelFreeNative,
  );

  Pointer<AllblueChannel> _channel;
  final bool tcp;
  final CustomChannelHooks? _customHooks;
  CustomFlowBridge? _customFlow;
  ChannelIoWorker? _readWorker;
  ChannelIoWorker? _writeWorker;

  final Set<void Function()> _packetWatchers = {};
  final Set<ChannelDataWatcher> _dataWatchers = <ChannelDataWatcher>{};
  final Set<ChannelStateWatcher> _stateWatchers = <ChannelStateWatcher>{};

  bool _closing = false;
  bool _closed = false;
  Future<void>? _closeFuture;
  int _inFlightOps = 0;
  Completer<void>? _idleCompleter;

  Pointer<AllblueChannel> _requireOpen() {
    if (_closing || _closed || _channel == nullptr) {
      throw const ALLBlueDisconnectedException('Channel is closed');
    }
    return _channel;
  }

  Future<T> _trackOp<T>(
      Future<T> Function(Pointer<AllblueChannel> ch) action) async {
    final ch = _requireOpen();
    _inFlightOps++;
    try {
      return await action(ch);
    } finally {
      _inFlightOps--;
      if (_inFlightOps == 0) {
        final completer = _idleCompleter;
        if (completer != null && !completer.isCompleted) {
          completer.complete();
        }
      }
    }
  }

  @override
  ConnectionState get state {
    if (_closed || _channel == nullptr) {
      return ConnectionState.disconnected;
    }
    final raw = AllblueNativeLibrary.instance.bindings.channelState(_channel);
    return ConnectionState.fromCode(raw);
  }

  DisconnectReason? _terminalReason;

  @override
  DisconnectReason? get disconnectReason {
    if (_terminalReason != null || _channel == nullptr) return _terminalReason;
    if (state != ConnectionState.disconnected) return null;
    final lib = AllblueNativeLibrary.instance;
    if (!lib.library.providesSymbol('allblue_channel_disconnect_reason')) {
      // A caller can load an older ABI-v1 library.
      return _terminalReason = const DisconnectReason(DisconnectKind.unknown);
    }
    final kind = calloc<Int32>();
    try {
      final getKind = lib.library.lookupFunction<
          Int32 Function(Pointer<AllblueChannel>, Pointer<Int32>),
          int Function(Pointer<AllblueChannel>,
              Pointer<Int32>)>('allblue_channel_disconnect_reason');
      lib.checkStatus(getKind(_channel, kind));
      final status = lib.library.lookupFunction<
              Int32 Function(Pointer<AllblueChannel>),
              int Function(Pointer<AllblueChannel>)>(
          'allblue_channel_disconnect_diagnostic')(_channel);
      final code = kind.value;
      return _terminalReason = DisconnectReason(
        code >= 1 && code <= DisconnectKind.values.length
            ? DisconnectKind.values[code - 1]
            : DisconnectKind.unknown,
        status: status == 0 ? null : status,
        message: status == 0 ? null : lib.lastErrorMessage(),
      );
    } finally {
      calloc.free(kind);
    }
  }

  @override
  int get maxPacketSize {
    if (_closed || _channel == nullptr) {
      return 0;
    }
    final hooks = _customHooks;
    if (hooks != null) {
      return hooks.maxPacketSize();
    }
    return AllblueNativeLibrary.instance.bindings
        .channelMaxPacketSize(_channel);
  }

  @override
  Future<WriteReport> writeReport(Uint8List data,
      {WriteMode mode = WriteMode.defaultMode,
      void Function()? onSubmitted}) async {
    if (_closed || _closing) {
      return WriteReport(
          outcome: WriteOutcome.failure,
          confirmation: WriteConfirmation.driverAccepted,
          confirmedBytes: 0,
          submittedUnknownBytes: 0,
          unsubmittedBytes: data.length,
          observesSubmission: false,
          error: const ALLBlueDisconnectedException('Channel is closed'));
    }
    return _trackOp((ch) => reportNativeWrite(
        ch,
        data,
        mode.code,
        onSubmitted,
        _customHooks?.report ??
            (_writeWorker ??= ChannelIoWorker()).writeReport));
  }

  @override
  Future<void> cancelWrites() async => cancelNativeWrites(_requireOpen());

  @override
  Future<void> write(
    Uint8List data, {
    WriteMode mode = WriteMode.defaultMode,
  }) {
    if (AllblueNativeLibrary.instance.library
        .providesSymbol('allblue_channel_prepare_write')) {
      return writeReport(data, mode: mode)
          .then((report) => report.throwIfFailed());
    }
    return _trackOp((ch) async {
      final hooks = _customHooks;
      if (hooks != null) {
        await hooks.write(data, mode.code);
        return;
      }
      final worker = _writeWorker ??= ChannelIoWorker();
      await worker.write(ch.address, data, mode.code);
    });
  }

  @override
  Future<void> writeCharacteristic(Uint8List data,
      {String? characteristicUuid,
      bool? withResponse,
      WriteMode mode = WriteMode.defaultMode}) {
    if (characteristicUuid?.contains('\u0000') ?? false) {
      throw ArgumentError('Embedded null in characteristic UUID');
    }
    return _trackOp((ch) => (_writeWorker ??= ChannelIoWorker()).write(
        ch.address, data, mode.code,
        bleOptions: [characteristicUuid, withResponse]));
  }

  @override
  Future<Uint8List> read({
    int maxBytes = 4096,
    Duration timeout = const Duration(seconds: 2),
  }) {
    if (maxBytes < 0) {
      return Future<Uint8List>.error(
        const ALLBlueInvalidArgException('maxBytes must be non-negative'),
      );
    }
    if (timeout.isNegative) {
      return Future<Uint8List>.error(
        const ALLBlueInvalidArgException('timeout must be non-negative'),
      );
    }
    return _trackOp((ch) async {
      if (maxBytes == 0) {
        return Uint8List(0);
      }
      final worker = _readWorker ??= ChannelIoWorker();
      try {
        return await worker.read(ch.address, maxBytes, timeout.inMilliseconds);
      } on ALLBlueDisconnectedException {
        if (!tcp || _closing) rethrow;
        final lib = AllblueNativeLibrary.instance;
        final status = lib.library.lookupFunction<
            Int32 Function(Pointer<AllblueChannel>),
            int Function(
                Pointer<AllblueChannel>)>('allblue_channel_terminal_error')(ch);
        lib.checkStatus(status);
        return Uint8List(0);
      }
    });
  }

  @override
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  }) {
    if (length < 0) {
      return Future<Uint8List>.error(
        const ALLBlueInvalidArgException('length must be non-negative'),
      );
    }
    if (timeout.isNegative) {
      return Future<Uint8List>.error(
        const ALLBlueInvalidArgException('timeout must be non-negative'),
      );
    }
    return _trackOp((ch) async {
      if (length == 0) {
        return Uint8List(0);
      }
      final worker = _readWorker ??= ChannelIoWorker();
      return worker.readExact(ch.address, length, timeout.inMilliseconds);
    });
  }

  @override
  Future<Uint8List> tryRead({int maxBytes = 4096}) async {
    if (maxBytes < 0) {
      throw const ALLBlueInvalidArgException('maxBytes must be non-negative');
    }
    final ch = _requireOpen();
    if (maxBytes == 0) {
      return Uint8List(0);
    }
    final lib = AllblueNativeLibrary.instance;
    final buf = calloc<Uint8>(maxBytes);
    final outRead = calloc<Size>();
    try {
      final status = lib.bindings.channelTryRead(ch, buf, maxBytes, outRead);
      lib.checkStatus(status);
      final count = outRead.value;
      if (count == 0) {
        return Uint8List(0);
      }
      return Uint8List.fromList(buf.asTypedList(count));
    } finally {
      calloc.free(buf);
      calloc.free(outRead);
    }
  }

  @override
  Future<void> clearReadBuffer() async {
    final ch = _requireOpen();
    final lib = AllblueNativeLibrary.instance;
    final status = lib.bindings.channelClearReadBuffer(ch);
    lib.checkStatus(status);
  }

  @override
  Stream<Uint8List> watch({int queueCapacity = 65536}) {
    if (queueCapacity <= 0) {
      return Stream<Uint8List>.error(
        const ALLBlueInvalidArgException('queueCapacity must be positive'),
      );
    }
    if (_closing || _closed || _channel == nullptr) {
      return const Stream<Uint8List>.empty();
    }
    late final ChannelDataWatcher watcher;
    watcher = ChannelDataWatcher(
      channel: _channel,
      queueCapacity: queueCapacity,
      onDisposed: _dataWatchers.remove,
    );
    _dataWatchers.add(watcher);
    return watcher.stream;
  }

  @override
  Stream<ALLBluePacket> watchPackets() => openPacketStream(
        () => _closing || _closed ? nullptr : _channel,
        _packetWatchers,
      );

  @override
  Stream<ConnectionState> watchState() {
    if (_closing || _closed || _channel == nullptr) {
      return const Stream<ConnectionState>.empty();
    }
    late final ChannelStateWatcher watcher;
    watcher = ChannelStateWatcher(
      channel: _channel,
      onDisposed: _stateWatchers.remove,
    );
    _stateWatchers.add(watcher);
    return watcher.stream;
  }

  @override
  Future<void> setCustomFlow(CustomFlowConfig? config) async {
    final ch = _requireOpen();
    final lib = AllblueNativeLibrary.instance;
    final next = config == null
        ? null
        : CustomFlowBridge(config, loopback: _customHooks != null);
    Pointer<AllblueCustomFlow> flow = nullptr;
    try {
      flow = next?.allocStruct() ?? nullptr;
      lib.checkStatus(lib.bindings.channelSetCustomFlow(ch, flow));
      next?.bind(ch);
    } catch (_) {
      next?.close();
      rethrow;
    } finally {
      if (flow != nullptr) calloc.free(flow);
    }
    // A successful replacement or uninstall has drained the previous callback.
    final previous = _customFlow;
    _customFlow = next;
    previous?.close();
  }

  @override
  Future<void> close() => _closeFuture ??= _performClose();

  Future<void> _performClose() async {
    if (_closed) {
      return;
    }
    _closing = true;
    final ch = _channel;

    final hooks = _customHooks;
    if (hooks != null) {
      await hooks.onBeforeClose();
    }

    // 1. Close Track A watchers before closing/freeing ch.
    for (final stop in _packetWatchers.toList()) {
      stop();
    }
    for (final watcher in _dataWatchers.toList()) {
      await watcher.close();
    }
    _dataWatchers.clear();

    // 2. Signal native channel close on a background isolate so any blocked
    //    read/write wakes up immediately.
    if (ch != nullptr) {
      try {
        await runChannelClose(ch.address);
      } on ALLBlueException {
        // Channel may already be disconnected; continue deterministic cleanup.
      }
    }

    // Capture the cause and finish state streams while the handle is valid.
    final reason = disconnectReason;
    for (final watcher in _stateWatchers.toList()) {
      if (reason != null) watcher.publishDisconnected();
      await watcher.close();
    }
    _stateWatchers.clear();

    // 3. Wait for all in-flight read/write operations to return before freeing.
    if (_inFlightOps > 0) {
      final idle = _idleCompleter ??= Completer<void>();
      await idle.future;
    }

    // 4. Native close drained custom flow parsers; safe to close callable now.
    final customFlow = _customFlow;
    _customFlow = null;
    customFlow?.close();

    // 5. Shut down lazy read/write workers.
    await _readWorker?.dispose();
    _readWorker = null;
    await _writeWorker?.dispose();
    _writeWorker = null;

    // 6. Release native channel memory exactly once.
    _channel = nullptr;
    _closed = true;
    if (hooks != null) {
      await hooks.onReleaseChannel();
    } else if (ch != nullptr) {
      _finalizer.detach(this);
      AllblueNativeLibrary.instance.bindings.channelFree(ch);
    }
  }
}
