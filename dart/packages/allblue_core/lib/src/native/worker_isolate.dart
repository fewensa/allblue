import 'dart:async';
import 'dart:collection';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../device.dart';
import '../exception.dart';
import '../transport.dart';
import 'bindings.dart';
import 'device_marshal.dart';
import 'library_loader.dart';
import 'worker_start.dart';
import 'write_report.dart';

export 'transport_openers.dart';

/// Result envelope sent back from a worker Isolate call.
final class WorkerCallResult<T> {
  const WorkerCallResult.ok(this.value)
      : status = 0,
        errorMessage = '';
  const WorkerCallResult.err(this.status, this.errorMessage) : value = null;

  final int status;
  final String errorMessage;
  final T? value;

  T unwrap() {
    if (status != 0) {
      throw ALLBlueException.fromStatus(status, errorMessage);
    }
    return value as T;
  }
}

/// Lazily-spawned background worker Isolate for blocking channel I/O calls.
///
/// Serializes requests queued onto this worker so `read` and `write` can run
/// on separate workers concurrently without blocking the caller/UI Isolate.
final class ChannelIoWorker {
  SendPort? _sendPort;
  ReceivePort? _responsePort;
  StreamSubscription<dynamic>? _responseSub;
  Future<void>? _starting;
  bool _disposed = false;
  int _nextId = 1;
  final Map<int, Completer<Object?>> _pending = <int, Completer<Object?>>{};

  Future<void> _ensureStarted() {
    if (_disposed) {
      throw const ALLBlueDisconnectedException('Channel I/O worker is closed');
    }
    if (_sendPort != null) {
      return Future<void>.value();
    }
    return _starting ??= _start();
  }

  Future<void> _start() async {
    final ready = Completer<SendPort>();
    final port = ReceivePort();
    _responsePort = port;
    _responseSub = port.listen((dynamic message) {
      final failure = workerFailure(message);
      if (failure != null) {
        _sendPort = null;
        if (!ready.isCompleted) ready.completeError(failure);
        for (final call in _pending.values) {
          call.completeError(failure);
        }
        _pending.clear();
        port.close();
        return;
      }
      if (!ready.isCompleted && message is SendPort) {
        ready.complete(message);
        return;
      }
      if (message is List && message.length == 2 && message[0] is int) {
        final id = message[0] as int;
        final completer = _pending.remove(id);
        completer?.complete(message[1]);
      }
    });
    try {
      _sendPort = await startWorker(_ioWorkerMain, port.sendPort,
          'allblue-io-worker', port.sendPort, ready);
    } catch (_) {
      port.close();
      rethrow;
    }
  }

  Future<void> write(int chAddress, Uint8List data, int writeMode,
      {List<Object?>? bleOptions}) async {
    await _ensureStarted();
    final transferable = TransferableTypedData.fromList(<TypedData>[data]);
    final raw = await _dispatch(<Object>[
      'write',
      chAddress,
      transferable,
      writeMode,
      if (bleOptions != null) bleOptions,
    ]);
    _unwrapStatus(raw);
  }

  Future<Object?> writeReport(List<Object> command) async {
    await _ensureStarted();
    return _dispatch(command);
  }

  Future<Uint8List> read(int chAddress, int maxBytes, int timeoutMs) async {
    await _ensureStarted();
    final raw = await _dispatch(<Object>[
      'read',
      chAddress,
      maxBytes,
      timeoutMs,
    ]);
    return _unwrapBytes(raw);
  }

  Future<Uint8List> readExact(int chAddress, int length, int timeoutMs) async {
    await _ensureStarted();
    final raw = await _dispatch(<Object>[
      'readExact',
      chAddress,
      length,
      timeoutMs,
    ]);
    return _unwrapBytes(raw);
  }

  Future<Object?> _dispatch(List<Object> payload) {
    final port = _sendPort;
    if (_disposed || port == null) {
      return Future<Object?>.error(
        const ALLBlueDisconnectedException('Channel I/O worker is closed'),
      );
    }
    final id = _nextId++;
    final completer = Completer<Object?>();
    _pending[id] = completer;
    port.send(<Object>[id, payload]);
    return completer.future;
  }

  /// Shuts down the worker Isolate cleanly once no operations are in flight.
  Future<void> dispose() async {
    if (_disposed) {
      return;
    }
    _disposed = true;
    final starting = _starting;
    if (starting != null) {
      try {
        await starting;
      } on Object {
        // Ignore startup errors during disposal.
      }
    }
    _sendPort?.send(null);
    for (final completer in _pending.values) {
      if (!completer.isCompleted) {
        completer.completeError(
          const ALLBlueDisconnectedException('Channel I/O worker disposed'),
        );
      }
    }
    _pending.clear();
    await _responseSub?.cancel();
    _responseSub = null;
    _responsePort?.close();
    _responsePort = null;
    _sendPort = null;
  }

  static void _unwrapStatus(Object? raw) {
    final list = raw! as List<Object?>;
    final status = list[0]! as int;
    if (status != 0) {
      throw ALLBlueException.fromStatus(status, list[1]! as String);
    }
  }

  static Uint8List _unwrapBytes(Object? raw) {
    final list = raw! as List<Object?>;
    final status = list[0]! as int;
    if (status != 0) {
      throw ALLBlueException.fromStatus(status, list[1]! as String);
    }
    final transferable = list[2] as TransferableTypedData?;
    if (transferable == null) {
      return Uint8List(0);
    }
    return transferable.materialize().asUint8List();
  }
}

void _ioWorkerMain(SendPort parentPort) {
  AllblueNativeLibrary.instance;
  final inbox = ReceivePort();
  parentPort.send(inbox.sendPort);

  final queue = Queue<List<Object>>();
  var closed = false;

  void processNext() {
    while (queue.isNotEmpty) {
      final item = queue.removeFirst();
      final id = item[0] as int;
      final cmd = item[1] as List<Object>;
      final reply = _executeIoCommand(cmd);
      parentPort.send(<Object>[id, reply]);
    }
    if (closed) {
      inbox.close();
    }
  }

  inbox.listen((dynamic message) {
    if (message == null) {
      closed = true;
      if (queue.isEmpty) {
        inbox.close();
      }
      return;
    }
    if (message is List<Object>) {
      queue.add(message);
      processNext();
    }
  });
}

List<Object?> _executeIoCommand(List<Object> cmd) {
  final lib = AllblueNativeLibrary.instance;
  final bindings = lib.bindings;
  final op = cmd[0] as String;
  if (op == 'report') return executePreparedWrite(cmd);
  final ch = Pointer<AllblueChannel>.fromAddress(cmd[1] as int);

  if (op == 'write') {
    final bytes = (cmd[2] as TransferableTypedData).materialize().asUint8List();
    final mode = cmd[3] as int;
    final buf = bytes.isEmpty ? nullptr : calloc<Uint8>(bytes.length);
    try {
      if (bytes.isNotEmpty) {
        buf.asTypedList(bytes.length).setAll(0, bytes);
      }
      final status = cmd.length == 4
          ? bindings.channelWrite(ch, buf, bytes.length, mode)
          : using((arena) {
              final options = cmd[4] as List<Object?>;
              final uuid = options[0] as String?;
              final response = options[1] as bool?;
              final write = lib.library.lookupFunction<
                  Int32 Function(Pointer<AllblueChannel>, Pointer<Utf8>, Int32,
                      Int32, Pointer<Uint8>, Size),
                  int Function(Pointer<AllblueChannel>, Pointer<Utf8>, int, int,
                      Pointer<Uint8>, int)>('allblue_ble_write_characteristic');
              return write(
                  ch,
                  uuid?.toNativeUtf8(allocator: arena) ?? nullptr,
                  response == null
                      ? -1
                      : response
                          ? 1
                          : 0,
                  mode,
                  buf,
                  bytes.length);
            });
      if (status != 0) {
        return <Object?>[status, lib.lastErrorMessage()];
      }
      return const <Object?>[0, ''];
    } finally {
      if (buf != nullptr) {
        calloc.free(buf);
      }
    }
  }

  if (op == 'read') {
    final maxBytes = cmd[2] as int;
    final timeoutMs = cmd[3] as int;
    if (maxBytes <= 0) {
      return <Object?>[0, '', null];
    }
    final buf = calloc<Uint8>(maxBytes);
    final outRead = calloc<Size>();
    try {
      final status = bindings.channelRead(
        ch,
        buf,
        maxBytes,
        timeoutMs,
        outRead,
      );
      if (status != 0) {
        return <Object?>[status, lib.lastErrorMessage(), null];
      }
      final count = outRead.value;
      if (count == 0) {
        return <Object?>[0, '', null];
      }
      final copy = Uint8List.fromList(buf.asTypedList(count));
      return <Object?>[
        0,
        '',
        TransferableTypedData.fromList(<TypedData>[copy]),
      ];
    } finally {
      calloc.free(buf);
      calloc.free(outRead);
    }
  }

  if (op == 'readExact') {
    final length = cmd[2] as int;
    final timeoutMs = cmd[3] as int;
    if (length <= 0) {
      return <Object?>[0, '', null];
    }
    final buf = calloc<Uint8>(length);
    try {
      final status = bindings.channelReadExact(ch, buf, length, timeoutMs);
      if (status != 0) {
        return <Object?>[status, lib.lastErrorMessage(), null];
      }
      final copy = Uint8List.fromList(buf.asTypedList(length));
      return <Object?>[
        0,
        '',
        TransferableTypedData.fromList(<TypedData>[copy]),
      ];
    } finally {
      calloc.free(buf);
    }
  }

  return const <Object?>[-10, 'Unknown worker command'];
}

/// Runs `allblue_channel_close` on a background Isolate so it never stalls UI.
Future<void> runChannelClose(int chAddress) async {
  final result = await Isolate.run<WorkerCallResult<void>>(() {
    final lib = AllblueNativeLibrary.instance;
    final ch = Pointer<AllblueChannel>.fromAddress(chAddress);
    final status = lib.bindings.channelClose(ch);
    if (status != 0) {
      return WorkerCallResult<void>.err(status, lib.lastErrorMessage());
    }
    return const WorkerCallResult<void>.ok(null);
  });
  result.unwrap();
}

/// Runs `allblue_devices` on a background Isolate and marshals all devices.
Future<List<ALLBlueDevice>> runListDevices(Transport transport) async {
  final code = transport.code;
  final result = await Isolate.run<WorkerCallResult<List<ALLBlueDevice>>>(() {
    final lib = AllblueNativeLibrary.instance;
    final outDevices = calloc<Pointer<AllblueDeviceNative>>();
    final outCount = calloc<Size>();
    try {
      final status = lib.bindings.devices(
        code,
        nullptr,
        nullptr,
        outDevices,
        outCount,
      );
      if (status != 0) {
        return WorkerCallResult<List<ALLBlueDevice>>.err(
          status,
          lib.lastErrorMessage(),
        );
      }
      final arrayPtr = outDevices.value;
      final count = outCount.value;
      try {
        final list = <ALLBlueDevice>[];
        for (var i = 0; i < count; i++) {
          list.add(marshalNativeDevice(arrayPtr + i));
        }
        return WorkerCallResult<List<ALLBlueDevice>>.ok(list);
      } finally {
        if (arrayPtr != nullptr) {
          lib.bindings.devicesFree(arrayPtr, count);
        }
      }
    } finally {
      calloc.free(outDevices);
      calloc.free(outCount);
    }
  });
  return result.unwrap();
}
