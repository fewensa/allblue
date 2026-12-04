import 'dart:async';
import 'dart:collection';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../hid_exception.dart';
import '../hid_info.dart';
import 'hid_bindings.dart';
import 'hid_library_loader.dart';
import 'hid_marshal.dart';
import 'hid_output.dart';
import 'worker_start.dart';

/// Result envelope sent back from a background HID worker Isolate.
final class HidWorkerResult<T> {
  const HidWorkerResult.ok(this.value)
      : status = 0,
        errorMessage = '';
  const HidWorkerResult.err(this.status, this.errorMessage) : value = null;

  final int status;
  final String errorMessage;
  final T? value;

  T unwrap() {
    if (status != 0) {
      throw ALLBlueHidException.fromStatus(status, errorMessage);
    }
    return value as T;
  }
}

/// Dedicated background worker Isolate for blocking HID FFI operations.
final class HidIoWorker {
  SendPort? _sendPort;
  ReceivePort? _responsePort;
  StreamSubscription<dynamic>? _responseSub;
  Future<void>? _starting;
  bool _disposed = false;
  int _nextId = 1;
  final Map<int, Completer<Object?>> _pending = <int, Completer<Object?>>{};

  Future<void> _ensureStarted() {
    if (_disposed) {
      throw const ALLBlueHidDisconnectedException('HID I/O worker is closed');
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
        _pending.remove(id)?.complete(message[1]);
      }
    });
    try {
      _sendPort = await startWorker(_hidIoWorkerMain, port.sendPort,
          'allblue-hid-io-worker', port.sendPort, ready);
    } catch (_) {
      port.close();
      rethrow;
    }
  }

  Future<Object?> reportOutput(List<Object> cmd) async {
    await _ensureStarted();
    return _dispatch(cmd);
  }

  Future<int> writeOutputReport(
    int devAddress,
    int reportId,
    Uint8List payload,
  ) async {
    await _ensureStarted();
    final transferable = TransferableTypedData.fromList(<TypedData>[payload]);
    final raw = await _dispatch(<Object>[
      'writeOutput',
      devAddress,
      reportId,
      transferable,
    ]);
    final list = raw! as List<Object?>;
    final status = list[0]! as int;
    if (status != 0) {
      throw ALLBlueHidException.fromStatus(status, list[1]! as String);
    }
    return list[2]! as int;
  }

  Future<(int reportId, Uint8List data)> readInputReport(
    int devAddress,
    int maxBytes,
    int timeoutMs,
  ) async {
    await _ensureStarted();
    final raw = await _dispatch(<Object>[
      'readInput',
      devAddress,
      maxBytes,
      timeoutMs,
    ]);
    final list = raw! as List<Object?>;
    final status = list[0]! as int;
    if (status != 0) {
      throw ALLBlueHidException.fromStatus(status, list[1]! as String);
    }
    final reportId = list[2]! as int;
    final transferable = list[3] as TransferableTypedData?;
    final bytes = transferable == null
        ? Uint8List(0)
        : transferable.materialize().asUint8List();
    return (reportId, bytes);
  }

  Future<void> sendFeatureReport(
    int devAddress,
    int reportId,
    Uint8List payload,
  ) async {
    await _ensureStarted();
    final transferable = TransferableTypedData.fromList(<TypedData>[payload]);
    final raw = await _dispatch(<Object>[
      'sendFeature',
      devAddress,
      reportId,
      transferable,
    ]);
    final list = raw! as List<Object?>;
    final status = list[0]! as int;
    if (status != 0) {
      throw ALLBlueHidException.fromStatus(status, list[1]! as String);
    }
  }

  Future<Uint8List> getFeatureReport(
    int devAddress,
    int reportId,
    int maxLength,
  ) async {
    await _ensureStarted();
    final raw = await _dispatch(<Object>[
      'getFeature',
      devAddress,
      reportId,
      maxLength,
    ]);
    final list = raw! as List<Object?>;
    final status = list[0]! as int;
    if (status != 0) {
      throw ALLBlueHidException.fromStatus(status, list[1]! as String);
    }
    final transferable = list[2] as TransferableTypedData?;
    if (transferable == null) {
      return Uint8List(0);
    }
    return transferable.materialize().asUint8List();
  }

  Future<Object?> _dispatch(List<Object> payload) {
    final port = _sendPort;
    if (_disposed || port == null) {
      return Future<Object?>.error(
        const ALLBlueHidDisconnectedException('HID I/O worker is closed'),
      );
    }
    final id = _nextId++;
    final completer = Completer<Object?>();
    _pending[id] = completer;
    port.send(<Object>[id, payload]);
    return completer.future;
  }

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
          const ALLBlueHidDisconnectedException('HID I/O worker disposed'),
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
}

void _hidIoWorkerMain(SendPort parentPort) {
  AllblueHidNativeLibrary.instance;
  final inbox = ReceivePort();
  parentPort.send(inbox.sendPort);

  final queue = Queue<List<Object>>();
  var closed = false;

  void drain() {
    while (queue.isNotEmpty) {
      final item = queue.removeFirst();
      final id = item[0] as int;
      final cmd = item[1] as List<Object>;
      final reply = _executeHidCommand(cmd);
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
      drain();
    }
  });
}

List<Object?> _executeHidCommand(List<Object> cmd) {
  final lib = AllblueHidNativeLibrary.instance;
  final bindings = lib.bindings;
  final op = cmd[0] as String;
  if (op == 'report') return executeOutput(cmd);
  final dev = Pointer<AllblueHidDevice>.fromAddress(cmd[1] as int);

  if (op == 'writeOutput') {
    final reportId = cmd[2] as int;
    final bytes = (cmd[3] as TransferableTypedData).materialize().asUint8List();
    final buf = bytes.isEmpty ? nullptr : calloc<Uint8>(bytes.length);
    final outWritten = calloc<Size>();
    try {
      if (bytes.isNotEmpty) {
        buf.asTypedList(bytes.length).setAll(0, bytes);
      }
      final status = bindings.writeOutputReport(
        dev,
        reportId,
        buf,
        bytes.length,
        outWritten,
      );
      if (status != 0) {
        return <Object?>[status, lib.lastErrorMessage(), 0];
      }
      return <Object?>[0, '', outWritten.value];
    } finally {
      if (buf != nullptr) {
        calloc.free(buf);
      }
      calloc.free(outWritten);
    }
  }

  if (op == 'readInput') {
    final maxBytes = cmd[2] as int;
    final timeoutMs = cmd[3] as int;
    final outReportId = calloc<Uint8>();
    final buf = maxBytes == 0 ? nullptr : calloc<Uint8>(maxBytes);
    final outLen = calloc<Size>();
    try {
      final status = bindings.readInputReport(
        dev,
        outReportId,
        buf,
        maxBytes,
        timeoutMs,
        outLen,
      );
      if (status != 0) {
        return <Object?>[status, lib.lastErrorMessage(), 0, null];
      }
      final len = outLen.value;
      final copy = len == 0
          ? null
          : TransferableTypedData.fromList(
              <TypedData>[Uint8List.fromList(buf.asTypedList(len))],
            );
      return <Object?>[0, '', outReportId.value, copy];
    } finally {
      calloc.free(outReportId);
      if (buf != nullptr) {
        calloc.free(buf);
      }
      calloc.free(outLen);
    }
  }

  if (op == 'sendFeature') {
    final reportId = cmd[2] as int;
    final bytes = (cmd[3] as TransferableTypedData).materialize().asUint8List();
    final buf = bytes.isEmpty ? nullptr : calloc<Uint8>(bytes.length);
    try {
      if (bytes.isNotEmpty) {
        buf.asTypedList(bytes.length).setAll(0, bytes);
      }
      final status = bindings.sendFeatureReport(
        dev,
        reportId,
        buf,
        bytes.length,
      );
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

  if (op == 'getFeature') {
    final reportId = cmd[2] as int;
    final maxLength = cmd[3] as int;
    final buf = maxLength == 0 ? nullptr : calloc<Uint8>(maxLength);
    final outLen = calloc<Size>();
    try {
      final status = bindings.getFeatureReport(
        dev,
        reportId,
        buf,
        maxLength,
        outLen,
      );
      if (status != 0) {
        return <Object?>[status, lib.lastErrorMessage(), null];
      }
      final len = outLen.value;
      final copy = len == 0
          ? null
          : TransferableTypedData.fromList(
              <TypedData>[Uint8List.fromList(buf.asTypedList(len))],
            );
      return <Object?>[0, '', copy];
    } finally {
      if (buf != nullptr) {
        calloc.free(buf);
      }
      calloc.free(outLen);
    }
  }

  return const <Object?>[-10, 'Unknown HID worker command'];
}

/// Runs `allblue_hid_devices` on a background Isolate and marshals all entries.
Future<List<ALLBlueHidInfo>> runHidListDevices() async {
  final result = await Isolate.run<HidWorkerResult<List<ALLBlueHidInfo>>>(() {
    final lib = AllblueHidNativeLibrary.instance;
    final outList = calloc<Pointer<AllblueHidInfoNative>>();
    final outCount = calloc<Size>();
    try {
      final status = lib.bindings.devices(nullptr, nullptr, outList, outCount);
      if (status != 0) {
        return HidWorkerResult<List<ALLBlueHidInfo>>.err(
          status,
          lib.lastErrorMessage(),
        );
      }
      final arrayPtr = outList.value;
      final count = outCount.value;
      try {
        final items = <ALLBlueHidInfo>[];
        for (var i = 0; i < count; i++) {
          items.add(marshalNativeHidInfo(arrayPtr[i]));
        }
        return HidWorkerResult<List<ALLBlueHidInfo>>.ok(items);
      } finally {
        if (arrayPtr != nullptr) {
          lib.bindings.devicesFree(arrayPtr, count);
        }
      }
    } finally {
      calloc.free(outList);
      calloc.free(outCount);
    }
  });
  return result.unwrap();
}

/// Runs `allblue_hid_open` on a background Isolate.
Future<int> runHidOpen(String deviceIdOrPath) async {
  final result = await Isolate.run<HidWorkerResult<int>>(() {
    final lib = AllblueHidNativeLibrary.instance;
    final keyPtr = deviceIdOrPath.toNativeUtf8();
    final outDev = calloc<Pointer<AllblueHidDevice>>();
    try {
      final status = lib.bindings.open(keyPtr, outDev);
      if (status != 0) {
        return HidWorkerResult<int>.err(status, lib.lastErrorMessage());
      }
      return HidWorkerResult<int>.ok(outDev.value.address);
    } finally {
      calloc.free(keyPtr);
      calloc.free(outDev);
    }
  });
  return result.unwrap();
}

/// Runs `allblue_hid_close` on a background Isolate.
Future<void> runHidClose(int devAddress) async {
  final result = await Isolate.run<HidWorkerResult<void>>(() {
    final lib = AllblueHidNativeLibrary.instance;
    final dev = Pointer<AllblueHidDevice>.fromAddress(devAddress);
    final status = lib.bindings.close(dev);
    if (status != 0) {
      return HidWorkerResult<void>.err(status, lib.lastErrorMessage());
    }
    return const HidWorkerResult<void>.ok(null);
  });
  result.unwrap();
}
