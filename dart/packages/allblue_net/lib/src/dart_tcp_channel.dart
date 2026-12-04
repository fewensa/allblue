import 'dart:async';
import 'dart:collection';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

/// An opt-in TCP channel using one public Dart VM [Socket].
///
/// The channel owns the socket's single inbound stream subscription and the
/// socket itself until [close]. The caller may use [socket] for metadata,
/// options and outgoing writes, but must not listen to its inbound stream or
/// independently close it while channel operations are pending. Drain inbound
/// bytes with [watch], [read], or [readExact]. Until the first pull read, a
/// live watcher receives the stream and the read buffer keeps its newest tail.
final class DartTcpChannel implements NetInfoChannel, DisconnectReasonChannel {
  DartTcpChannel._(this.socket, this._readBufferCapacity)
      : netInfo = NetInfo(
            localIp: socket.address.address,
            localPort: socket.port,
            remoteIp: socket.remoteAddress.address,
            remotePort: socket.remotePort) {
    // Socket.listen throws StateError if another reader already owns it.
    // No socket option or close is attempted before that failure, so an
    // unsuccessful adoption leaves the caller's Socket in their possession.
    _subscription = socket.listen(_onData, onError: _onError, onDone: _onDone);
  }

  /// Adopts an unlistened [socket]. Success transfers close ownership here.
  /// Failure leaves the caller's socket open and unchanged.
  factory DartTcpChannel.adopt(
    Socket socket, {
    int readBufferCapacity = 1024 * 1024,
  }) {
    RangeError.checkValueInInterval(readBufferCapacity, 1, 0x7fffffff);
    return DartTcpChannel._(socket, readBufferCapacity);
  }

  /// Opens exactly one Dart VM TCP socket and exposes it as [socket].
  ///
  /// Only public [Socket.connect] options are accepted. Native-only
  /// [TcpEndpoint] features such as interface/network-handle binding,
  /// keepalive tuning, socket buffer sizes and overflow policy remain on the
  /// default FFI path; they are never silently ignored here.
  static Future<DartTcpChannel> connect(
    String host,
    int port, {
    Duration timeout = const Duration(seconds: 5),
    bool tcpNoDelay = true,
    Object? sourceAddress,
    int sourcePort = 0,
    int readBufferCapacity = 1024 * 1024,
  }) async {
    RangeError.checkValueInInterval(port, 1, 65535, 'port');
    RangeError.checkValueInInterval(sourcePort, 0, 65535, 'sourcePort');
    RangeError.checkValueInInterval(
      readBufferCapacity,
      1,
      0x7fffffff,
      'readBufferCapacity',
    );
    if (timeout.isNegative) {
      throw ArgumentError.value(timeout, 'timeout', 'Must not be negative');
    }
    if (sourceAddress != null &&
        sourceAddress is! String &&
        sourceAddress is! InternetAddress) {
      throw ArgumentError.value(
        sourceAddress,
        'sourceAddress',
        'Must be a String or InternetAddress',
      );
    }
    final socket = await Socket.connect(
      host,
      port,
      timeout: timeout,
      sourceAddress: sourceAddress,
      sourcePort: sourcePort,
    );
    try {
      if (!socket.setOption(SocketOption.tcpNoDelay, tcpNoDelay)) {
        throw const ALLBlueUnsupportedException('tcpNoDelay could not be set');
      }
      return DartTcpChannel.adopt(
        socket,
        readBufferCapacity: readBufferCapacity,
      );
    } catch (_) {
      socket.destroy();
      rethrow;
    }
  }

  /// The exact live socket used for this channel, including its peer metadata
  /// and public socket options. It becomes unusable after [close].
  final Socket socket;
  @override
  final NetInfo netInfo;
  DisconnectReason? _reason;
  @override
  DisconnectReason? get disconnectReason => _reason;
  final int _readBufferCapacity;
  late final StreamSubscription<Uint8List> _subscription;
  final ListQueue<Uint8List> _buffer = ListQueue<Uint8List>();
  final ListQueue<_PendingRead> _reads = ListQueue<_PendingRead>();
  final Set<_ByteWatcher> _watchers = <_ByteWatcher>{};
  final Set<StreamController<ConnectionState>> _stateWatchers = {};
  _PendingWrite? _activeWrite;
  Future<void>? _closeFuture;
  Future<void> _writeTail = Future<void>.value();
  int _bufferOffset = 0;
  int _bufferLength = 0;
  bool _pullStarted = false;
  bool get _watchOnly => !_pullStarted && _watchers.isNotEmpty;
  bool _paused = false;
  bool _eof = false;
  bool _closed = false;
  Object? _terminalError;
  ConnectionState _state = ConnectionState.connected;

  /// The original socket stream error, if the connection failed asynchronously.
  /// Channel read and watch operations also receive this same error.
  Object? get terminalError => _terminalError;

  @override
  ConnectionState get state => _state;

  /// Maximum size of [WriteMode.singlePacket]. TCP itself has no packet edges.
  @override
  int get maxPacketSize => 65536;

  void _requireWritable() {
    if (_closed || _eof || _terminalError != null) {
      throw _terminalError ??
          const ALLBlueDisconnectedException('TCP channel is disconnected');
    }
  }

  @override
  Future<void> write(Uint8List data, {WriteMode mode = WriteMode.defaultMode}) {
    try {
      _requireWritable();
      if (mode != WriteMode.defaultMode && mode != WriteMode.singlePacket) {
        throw ALLBlueUnsupportedException(
          'Write mode ${mode.name} is unavailable for Dart TCP',
        );
      }
      if (mode == WriteMode.singlePacket && data.length > maxPacketSize) {
        throw const ALLBluePacketTooBigException(
          'singlePacket exceeds Dart TCP maxPacketSize',
        );
      }
    } catch (error, stack) {
      return Future<void>.error(error, stack);
    }
    // Copy before the caller can mutate the bytes while queued behind a write.
    final bytes = Uint8List.fromList(data);
    final result = _writeTail.then((_) async {
      _requireWritable();
      socket.add(bytes);
      await _flushCurrentWrite();
    });
    _writeTail = result.catchError((Object _) {});
    return result;
  }

  Future<void> _flushCurrentWrite() {
    final pending = _PendingWrite();
    _activeWrite = pending;
    try {
      // The socket may complete this Future after a close or reset. Keep its
      // error handler attached, but retain only the currently active write.
      unawaited(socket.flush().then<void>(
            (_) => _finishWrite(pending),
            onError: (Object error, StackTrace stack) =>
                _finishWrite(pending, error, stack),
          ));
    } catch (error, stack) {
      // A Socket implementation may throw synchronously from flush().
      _finishWrite(pending, error, stack);
    }
    return pending.completer.future;
  }

  void _finishWrite(_PendingWrite pending, [Object? error, StackTrace? stack]) {
    if (!identical(_activeWrite, pending)) return;
    _activeWrite = null;
    if (error == null) {
      pending.completer.complete();
    } else {
      pending.completer.completeError(error, stack);
    }
  }

  void _interruptWrite(Object error, [StackTrace? stack]) {
    final pending = _activeWrite;
    if (pending == null) return;
    _activeWrite = null;
    pending.completer.completeError(error, stack);
  }

  @override
  Future<Uint8List> read({
    int maxBytes = 4096,
    Duration timeout = const Duration(seconds: 2),
  }) =>
      _read(maxBytes, false, timeout);

  @override
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  }) =>
      _read(length, true, timeout);

  Future<Uint8List> _read(int count, bool exact, Duration timeout) {
    if (count < 0 || timeout.isNegative) {
      return Future<Uint8List>.error(
        const ALLBlueInvalidArgException(
          'Read count and timeout must be non-negative',
        ),
      );
    }
    if (_closed) {
      return Future<Uint8List>.error(
        const ALLBlueDisconnectedException('TCP channel is closed'),
      );
    }
    if (count == 0) return Future<Uint8List>.value(Uint8List(0));
    if (_terminalError case final error?) {
      if (_bufferLength == 0) return Future<Uint8List>.error(error);
    }
    _pullStarted = true;
    final pending = _PendingRead(count, exact);
    _reads.add(pending);
    _drainReads();
    if (!pending.completer.isCompleted && timeout == Duration.zero) {
      _reads.remove(pending);
      _restore(pending);
      pending.fail(const ALLBlueTimeoutException('TCP read timed out'));
      _drainReads();
    } else if (!pending.completer.isCompleted) {
      pending.timer = Timer(timeout, () {
        _reads.remove(pending);
        _restore(pending);
        pending.fail(const ALLBlueTimeoutException('TCP read timed out'));
        _drainReads();
      });
    }
    return pending.completer.future;
  }

  @override
  Future<Uint8List> tryRead({int maxBytes = 4096}) async {
    if (maxBytes < 0) {
      throw const ALLBlueInvalidArgException('maxBytes must be non-negative');
    }
    if (_closed) {
      throw const ALLBlueDisconnectedException('TCP channel is closed');
    }
    if (_terminalError case final error?) {
      if (_bufferLength == 0) throw error;
    }
    if (_reads.isNotEmpty || maxBytes == 0) return Uint8List(0);
    _pullStarted = true;
    final bytes = _take(maxBytes);
    _resumeIfNeeded();
    return bytes;
  }

  @override
  Future<void> clearReadBuffer() async {
    if (_closed) {
      throw const ALLBlueDisconnectedException('TCP channel is closed');
    }
    _buffer.clear();
    _bufferOffset = 0;
    _bufferLength = 0;
    _resumeIfNeeded();
  }

  @override
  Stream<Uint8List> watch({int queueCapacity = 65536}) {
    if (queueCapacity <= 0) {
      return Stream<Uint8List>.error(
        const ALLBlueInvalidArgException('queueCapacity must be positive'),
      );
    }
    if (_state == ConnectionState.disconnected) {
      return const Stream<Uint8List>.empty();
    }
    late final _ByteWatcher watcher;
    watcher = _ByteWatcher(
      queueCapacity,
      onListen: () {
        _watchers.add(watcher);
        if (_watchOnly) {
          _trimWatchMirror();
          _resumeIfNeeded();
        }
      },
      onCancel: () => _watchers.remove(watcher),
    );
    return watcher.stream;
  }

  @override
  Stream<ConnectionState> watchState() {
    if (_state == ConnectionState.disconnected) {
      return const Stream<ConnectionState>.empty();
    }
    late final StreamController<ConnectionState> controller;
    controller = StreamController<ConnectionState>(
      sync: true,
      onListen: () => _stateWatchers.add(controller),
      onCancel: () => _stateWatchers.remove(controller),
    );
    return controller.stream;
  }

  @override
  Future<void> setCustomFlow(CustomFlowConfig? config) async {
    if (config != null) {
      throw const ALLBlueUnsupportedException(
        'Custom flow control is unavailable for Dart TCP',
      );
    }
  }

  @override
  Future<void> close() => _closeFuture ??= _performClose();

  Future<void> _performClose() async {
    if (_closed) return;
    if (_state != ConnectionState.disconnected) {
      _setState(ConnectionState.disconnecting);
    }
    _closed = true;
    _interruptWrite(
        const ALLBlueDisconnectedException('TCP channel closed during write'));
    socket.destroy();
    await _subscription.cancel();
    _failReads(const ALLBlueDisconnectedException('TCP channel is closed'));
    _finishStreams();
    _reason ??= const DisconnectReason(DisconnectKind.localClose);
    if (_state != ConnectionState.disconnected) {
      _setState(ConnectionState.disconnected);
    }
    for (final controller in _stateWatchers.toList()) {
      unawaited(controller.close());
    }
    _stateWatchers.clear();
  }

  void _onData(Uint8List data) {
    if (_closed || _eof) return;
    final copy = Uint8List.fromList(data);
    _buffer.add(copy);
    _bufferLength += copy.length;
    if (_watchOnly) _trimWatchMirror();
    for (final watcher in _watchers.toList()) {
      watcher.add(copy);
    }
    if (_closed) return;
    _drainReads();
    if (!_watchOnly && _bufferLength >= _readBufferCapacity && !_paused) {
      _paused = true;
      _subscription.pause();
    }
  }

  void _onError(Object error, StackTrace stack) {
    if (_closed || _eof) return;
    _terminalError = error;
    _eof = true;
    _interruptWrite(error, stack);
    _drainReads();
    for (final watcher in _watchers.toList()) {
      watcher.addError(error, stack);
    }
    _finishStreams();
    _reason = DisconnectReason(DisconnectKind.transportError,
        message: error.toString());
    _setState(ConnectionState.disconnected);
    for (final controller in _stateWatchers.toList()) {
      unawaited(controller.close());
    }
    _stateWatchers.clear();
    socket.destroy();
  }

  void _onDone() {
    if (_closed || _eof) return;
    _eof = true;
    _interruptWrite(
        const ALLBlueDisconnectedException('TCP peer closed during write'));
    _drainReads();
    _finishStreams();
    _reason = const DisconnectReason(DisconnectKind.peerClosed);
    _setState(ConnectionState.disconnected);
    for (final controller in _stateWatchers.toList()) {
      unawaited(controller.close());
    }
    _stateWatchers.clear();
  }

  void _setState(ConnectionState next) {
    _state = next;
    for (final controller in _stateWatchers.toList()) {
      if (!controller.isClosed) controller.add(next);
    }
  }

  void _finishStreams() {
    for (final watcher in _watchers.toList()) {
      watcher.close();
    }
    _watchers.clear();
  }

  void _failReads(Object error, [StackTrace? stack]) {
    for (final pending in _reads.toList()) {
      pending.fail(error, stack);
    }
    _reads.clear();
  }

  void _drainReads() {
    while (_reads.isNotEmpty) {
      final pending = _reads.first;
      if (_bufferLength > 0) {
        final bytes = _take(pending.remaining);
        pending.add(bytes);
      }
      if (pending.ready || (_eof && !pending.exact && _terminalError == null)) {
        _reads.removeFirst();
        pending.complete();
        continue;
      }
      if (_eof) {
        _reads.removeFirst();
        _restore(pending);
        pending.fail(
          _terminalError ??
              const ALLBlueDisconnectedException(
                'TCP peer closed before readExact completed',
              ),
        );
        continue;
      }
      break;
    }
    _resumeIfNeeded();
  }

  void _restore(_PendingRead pending) {
    if (!pending.exact || pending.bytes.isEmpty) return;
    if (_buffer.isNotEmpty && _bufferOffset > 0) {
      final first = _buffer.removeFirst();
      _buffer.addFirst(Uint8List.sublistView(first, _bufferOffset));
      _bufferOffset = 0;
    }
    final prefix = pending.bytes.toBytes();
    _buffer.addFirst(prefix);
    _bufferLength += prefix.length;
  }

  Uint8List _take(int maxBytes) {
    final count = maxBytes < _bufferLength ? maxBytes : _bufferLength;
    final result = Uint8List(count);
    var copied = 0;
    while (copied < count) {
      final first = _buffer.first;
      final part = first.length - _bufferOffset;
      final length = part < count - copied ? part : count - copied;
      result.setRange(copied, copied + length, first, _bufferOffset);
      copied += length;
      _bufferOffset += length;
      if (_bufferOffset == first.length) {
        _buffer.removeFirst();
        _bufferOffset = 0;
      }
    }
    _bufferLength -= count;
    return result;
  }

  void _trimWatchMirror() {
    while (_bufferLength > _readBufferCapacity) {
      final first = _buffer.removeFirst();
      final available = first.length - _bufferOffset;
      final excess = _bufferLength - _readBufferCapacity;
      if (available > excess) {
        // Copy the retained tail to release the backing store of a large burst.
        _buffer.addFirst(first.sublist(_bufferOffset + excess));
        _bufferLength -= excess;
      } else {
        _bufferLength -= available;
      }
      _bufferOffset = 0;
    }
  }

  void _resumeIfNeeded() {
    if (_paused &&
        (_watchOnly || _bufferLength < _readBufferCapacity) &&
        !_eof &&
        !_closed) {
      _paused = false;
      _subscription.resume();
    }
  }
}

final class _PendingWrite {
  final Completer<void> completer = Completer<void>();
}

final class _PendingRead {
  _PendingRead(this.target, this.exact);
  final int target;
  final bool exact;
  final BytesBuilder bytes = BytesBuilder(copy: false);
  final Completer<Uint8List> completer = Completer<Uint8List>();
  Timer? timer;
  int get remaining => target - bytes.length;
  bool get ready => exact ? bytes.length == target : bytes.length > 0;
  void add(Uint8List chunk) => bytes.add(chunk);
  void complete() {
    timer?.cancel();
    if (!completer.isCompleted) completer.complete(bytes.toBytes());
  }

  void fail(Object error, [StackTrace? stack]) {
    timer?.cancel();
    if (!completer.isCompleted) completer.completeError(error, stack);
  }
}

final class _ByteWatcher {
  _ByteWatcher(
    this.capacity, {
    required this.onListen,
    required this.onCancel,
  }) {
    controller = StreamController<Uint8List>(
      sync: true,
      onListen: () {
        active = true;
        onListen();
      },
      onPause: () => paused = true,
      onResume: _drain,
      onCancel: onCancel,
    );
  }
  final int capacity;
  final void Function() onListen;
  final void Function() onCancel;
  late final StreamController<Uint8List> controller;
  final ListQueue<Uint8List> pending = ListQueue<Uint8List>();
  int pendingBytes = 0;
  bool active = false;
  bool paused = false;
  Stream<Uint8List> get stream => controller.stream;
  void add(Uint8List chunk) {
    if (!active || controller.isClosed) return;
    if (!paused && pending.isEmpty) {
      controller.add(chunk);
      return;
    }
    if (pendingBytes + chunk.length > capacity) {
      controller.addError(StateError('Dart TCP watch queue overflow'));
      close();
      return;
    }
    pending.add(chunk);
    pendingBytes += chunk.length;
    _drain();
  }

  void addError(Object error, StackTrace stack) {
    if (active && !controller.isClosed) controller.addError(error, stack);
  }

  void _drain() {
    paused = controller.isPaused;
    while (!paused && pending.isNotEmpty && !controller.isClosed) {
      final chunk = pending.removeFirst();
      pendingBytes -= chunk.length;
      controller.add(chunk);
      paused = controller.isPaused;
    }
  }

  void close() {
    if (!controller.isClosed) unawaited(controller.close());
    onCancel();
  }
}
