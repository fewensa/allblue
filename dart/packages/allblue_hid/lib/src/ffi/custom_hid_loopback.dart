import 'dart:async';
import 'dart:collection';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../hid_exception.dart';
import '../hid_info.dart';
import '../hid_write_report.dart';
import 'ffi_hid_device.dart';
import 'hid_bindings.dart';
import 'hid_library_loader.dart';
import 'hid_output.dart';
import 'worker_start.dart';

/// Hardware-free native HID loopback device backed by `allblue_hid_open_custom`.
final class CustomHidLoopbackDevice implements HidOutputReportingDevice {
  CustomHidLoopbackDevice._({
    required FfiALLBlueHidDevice inner,
    required Pointer<AllblueHidInputSink> sink,
    required List<(int reportId, Uint8List payload)> recordedOutputs,
    required Map<int, Uint8List> storedFeatures,
  })  : _inner = inner,
        _sink = sink,
        _recordedOutputs = recordedOutputs,
        _storedFeatures = storedFeatures;

  final FfiALLBlueHidDevice _inner;
  Pointer<AllblueHidInputSink> _sink;
  final List<(int reportId, Uint8List payload)> _recordedOutputs;
  final Map<int, Uint8List> _storedFeatures;
  bool _closed = false;

  /// Recorded `(reportId, payload)` output reports observed by the C vtable.
  List<(int reportId, Uint8List payload)> get recordedOutputs =>
      List<(int, Uint8List)>.unmodifiable(_recordedOutputs);

  /// Stored feature reports keyed by `reportId`.
  Map<int, Uint8List> get storedFeatures =>
      Map<int, Uint8List>.unmodifiable(_storedFeatures);

  /// Opens a real `allblue_hid_device_t` via `allblue_hid_open_custom`.
  static Future<CustomHidLoopbackDevice> open({
    bool echoOutputToInput = false,
  }) async {
    final readyCompleter = Completer<_HidDriverOpenReply>();
    final pending = <int, Completer<Object?>>{};
    var nextId = 1;

    final recordedOutputs = <(int, Uint8List)>[];
    final storedFeatures = <int, Uint8List>{};

    final parentPort = ReceivePort();
    late final StreamSubscription<dynamic> parentSub;
    ALLBlueHidInternalException? terminalError;
    parentSub = parentPort.listen((dynamic message) {
      final failure = workerFailure(message);
      if (failure != null) {
        terminalError ??= failure;
        if (!readyCompleter.isCompleted) readyCompleter.completeError(failure);
        for (final call in pending.values) {
          call.completeError(failure);
        }
        pending.clear();
        return;
      }
      if (message is List && message.isNotEmpty) {
        final kind = message[0];
        if (kind == 'ready' && !readyCompleter.isCompleted) {
          readyCompleter.complete(
            _HidDriverOpenReply(
              sendPort: message[1] as SendPort?,
              devAddress: message[2] as int,
              sinkAddress: message[3] as int,
              status: message[4] as int,
              errorMessage: message[5] as String,
            ),
          );
          return;
        }
        if (kind == 'output') {
          final reportId = message[1] as int;
          final payload =
              (message[2] as TransferableTypedData).materialize().asUint8List();
          recordedOutputs.add((reportId, payload));
          return;
        }
        if (kind == 'feature') {
          final reportId = message[1] as int;
          final payload =
              (message[2] as TransferableTypedData).materialize().asUint8List();
          storedFeatures[reportId] = payload;
          return;
        }
        if (kind == 'reply' && message.length == 3) {
          final id = message[1] as int;
          pending.remove(id)?.complete(message[2]);
          return;
        }
      }
    });

    late final _HidDriverOpenReply reply;
    try {
      reply = await startWorker(
        _hidDriverIsolateMain,
        <Object>[parentPort.sendPort, echoOutputToInput],
        'allblue-hid-custom-loopback',
        parentPort.sendPort,
        readyCompleter,
      );
      if (reply.status != 0 || reply.sendPort == null) {
        throw ALLBlueHidException.fromStatus(reply.status, reply.errorMessage);
      }
    } catch (_) {
      await parentSub.cancel();
      parentPort.close();
      rethrow;
    }

    final driverSendPort = reply.sendPort!;
    final sinkPtr = Pointer<AllblueHidInputSink>.fromAddress(reply.sinkAddress);

    Future<Object?> sendCmd(List<Object> payload) {
      final error = terminalError;
      if (error != null) return Future.error(error);
      final id = nextId++;
      final completer = Completer<Object?>();
      pending[id] = completer;
      driverSendPort.send(<Object>[id, payload]);
      return completer.future;
    }

    late final CustomHidLoopbackDevice loopback;

    final inner = FfiALLBlueHidDevice.fromAddress(
      reply.devAddress,
      customHooks: CustomHidHooks(
        reportOutput: sendCmd,
        writeOutputReport: (int reportId, Uint8List payload) async {
          final t = TransferableTypedData.fromList(<TypedData>[payload]);
          final raw = (await sendCmd(<Object>['writeOutput', reportId, t]))!
              as List<Object?>;
          final status = raw[0]! as int;
          if (status != 0) {
            throw ALLBlueHidException.fromStatus(status, raw[1]! as String);
          }
          return raw[2]! as int;
        },
        sendFeatureReport: (int reportId, Uint8List payload) async {
          final t = TransferableTypedData.fromList(<TypedData>[payload]);
          final raw = (await sendCmd(<Object>['sendFeature', reportId, t]))!
              as List<Object?>;
          final status = raw[0]! as int;
          if (status != 0) {
            throw ALLBlueHidException.fromStatus(status, raw[1]! as String);
          }
        },
        getFeatureReport: (int reportId, int maxLength) async {
          final raw =
              (await sendCmd(<Object>['getFeature', reportId, maxLength]))!
                  as List<Object?>;
          final status = raw[0]! as int;
          if (status != 0) {
            throw ALLBlueHidException.fromStatus(status, raw[1]! as String);
          }
          final t = raw[2] as TransferableTypedData?;
          return t == null ? Uint8List(0) : t.materialize().asUint8List();
        },
        onBeforeClose: () async {
          loopback._closed = true;
          loopback._sink = nullptr;
        },
        onReleaseDevice: () async {
          try {
            await sendCmd(const <Object>['shutdown']);
          } finally {
            await parentSub.cancel();
            parentPort.close();
          }
        },
      ),
    );

    loopback = CustomHidLoopbackDevice._(
      inner: inner,
      sink: sinkPtr,
      recordedOutputs: recordedOutputs,
      storedFeatures: storedFeatures,
    );
    return loopback;
  }

  /// Pushes a synthetic input report into both Track A and Track B queues.
  void pushInputReport(int reportId, Uint8List payload) {
    validateHidReportId(reportId);
    if (_closed || _sink == nullptr) {
      throw const ALLBlueHidDisconnectedException(
        'Loopback HID device is closed',
      );
    }
    final buf = payload.isEmpty ? nullptr : calloc<Uint8>(payload.length);
    try {
      if (payload.isNotEmpty) {
        buf.asTypedList(payload.length).setAll(0, payload);
      }
      final status = AllblueHidNativeLibrary.instance.bindings.inputSinkPush(
        _sink,
        reportId,
        buf,
        payload.length,
      );
      AllblueHidNativeLibrary.instance.checkStatus(status);
    } finally {
      if (buf != nullptr) {
        calloc.free(buf);
      }
    }
  }

  /// Signals peer disconnect on the native input sink.
  void disconnect() {
    if (_closed || _sink == nullptr) {
      return;
    }
    AllblueHidNativeLibrary.instance.bindings.inputSinkDisconnect(_sink);
  }

  @override
  Future<HidWriteReport> writeReport(int id, Uint8List payload, {void Function()? onSubmitted}) =>
      _inner.writeReport(id,payload,onSubmitted:onSubmitted);
  @override
  Future<void> cancelWrites() => _inner.cancelWrites();

  @override
  Future<int> writeOutputReport(int reportId, Uint8List payload) =>
      _inner.writeOutputReport(reportId, payload);

  @override
  Future<(int reportId, Uint8List data)> readInputReport({
    int maxBytes = 64,
    Duration timeout = const Duration(seconds: 5),
  }) =>
      _inner.readInputReport(maxBytes: maxBytes, timeout: timeout);

  @override
  Future<void> sendFeatureReport(int reportId, Uint8List payload) =>
      _inner.sendFeatureReport(reportId, payload);

  @override
  Future<Uint8List> getFeatureReport(int reportId, {int maxLength = 64}) =>
      _inner.getFeatureReport(reportId, maxLength: maxLength);

  @override
  Stream<HidInputReport> watchInputReports({int queueCapacity = 256}) =>
      _inner.watchInputReports(queueCapacity: queueCapacity);

  @override
  Future<void> clearReadBuffer() => _inner.clearReadBuffer();

  @override
  Future<void> close() => _inner.close();
}

final class _HidDriverOpenReply {
  const _HidDriverOpenReply({
    required this.sendPort,
    required this.devAddress,
    required this.sinkAddress,
    required this.status,
    required this.errorMessage,
  });

  final SendPort? sendPort;
  final int devAddress;
  final int sinkAddress;
  final int status;
  final String errorMessage;
}

void _hidDriverIsolateMain(List<Object> init) {
  final parentPort = init[0] as SendPort;
  final echoOutputToInput = init[1] as bool;

  final lib = AllblueHidNativeLibrary.instance;
  final bindings = lib.bindings;

  Pointer<AllblueHidInputSink> boundSink = nullptr;
  final featureStore = <int, Uint8List>{};

  final bindCb = NativeCallable<AllblueHidCustomBindNative>.isolateLocal(
    (Pointer<Void> ctx, Pointer<AllblueHidInputSink> sink) {
      boundSink = sink;
    },
  );
  final writeOutputCb =
      NativeCallable<AllblueHidCustomWriteOutputNative>.isolateLocal(
    (
      Pointer<Void> ctx,
      int reportId,
      Pointer<Uint8> payload,
      int len,
      Pointer<Size> outWritten,
    ) {
      final copy = (payload == nullptr || len == 0)
          ? Uint8List(0)
          : Uint8List.fromList(payload.asTypedList(len));
      if (outWritten != nullptr) {
        outWritten.value = len;
      }
      parentPort.send(<Object>[
        'output',
        reportId,
        TransferableTypedData.fromList(<TypedData>[copy]),
      ]);
      if (echoOutputToInput && boundSink != nullptr) {
        bindings.inputSinkPush(boundSink, reportId, payload, len);
      }
      return 0;
    },
    exceptionalReturn: -10,
  );
  final sendFeatureCb =
      NativeCallable<AllblueHidCustomSendFeatureNative>.isolateLocal(
    (
      Pointer<Void> ctx,
      int reportId,
      Pointer<Uint8> payload,
      int len,
    ) {
      final copy = (payload == nullptr || len == 0)
          ? Uint8List(0)
          : Uint8List.fromList(payload.asTypedList(len));
      featureStore[reportId] = copy;
      parentPort.send(<Object>[
        'feature',
        reportId,
        TransferableTypedData.fromList(<TypedData>[copy]),
      ]);
      return 0;
    },
    exceptionalReturn: -10,
  );
  final getFeatureCb =
      NativeCallable<AllblueHidCustomGetFeatureNative>.isolateLocal(
    (
      Pointer<Void> ctx,
      int reportId,
      Pointer<Uint8> buf,
      int cap,
      Pointer<Size> outLen,
    ) {
      final stored = featureStore[reportId];
      if (stored == null) {
        return HidErrorCode.notFound.code;
      }
      if (stored.length > cap) {
        return HidErrorCode.packetTooBig.code;
      }
      if (stored.isNotEmpty && buf != nullptr) {
        buf.asTypedList(stored.length).setAll(0, stored);
      }
      if (outLen != nullptr) {
        outLen.value = stored.length;
      }
      return 0;
    },
    exceptionalReturn: -10,
  );

  final vtable = calloc<AllblueHidCustomVtableNative>();
  final outDev = calloc<Pointer<AllblueHidDevice>>();
  var openStatus = -10;
  var openError = '';
  Pointer<AllblueHidDevice> devPtr = nullptr;

  try {
    vtable.ref
      ..structSize = sizeOf<AllblueHidCustomVtableNative>()
      ..userData = nullptr
      ..bind = bindCb.nativeFunction
      ..writeOutput = writeOutputCb.nativeFunction
      ..sendFeature = sendFeatureCb.nativeFunction
      ..getFeature = getFeatureCb.nativeFunction
      ..destroy = nullptr;

    openStatus = bindings.openCustom(vtable, outDev);
    if (openStatus != 0) {
      openError = lib.lastErrorMessage();
    } else {
      devPtr = outDev.value;
    }
  } finally {
    calloc.free(vtable);
    calloc.free(outDev);
  }

  if (openStatus != 0) {
    if (boundSink != nullptr) {
      bindings.inputSinkFree(boundSink);
      boundSink = nullptr;
    }
    bindCb.close();
    writeOutputCb.close();
    sendFeatureCb.close();
    getFeatureCb.close();
    parentPort.send(<Object?>['ready', null, 0, 0, openStatus, openError]);
    return;
  }

  final inbox = ReceivePort();
  parentPort.send(<Object?>[
    'ready',
    inbox.sendPort,
    devPtr.address,
    boundSink.address,
    0,
    '',
  ]);

  final queue = Queue<List<Object>>();
  void drain() {
    while (queue.isNotEmpty) {
      final item = queue.removeFirst();
      final id = item[0] as int;
      final cmd = item[1] as List<Object>;
      final op = cmd[0] as String;

      if (op == 'report') {
        parentPort.send(<Object>['reply',id,executeOutput(cmd)]);
        continue;
      }
      if (op == 'writeOutput') {
        final reportId = cmd[1] as int;
        final bytes =
            (cmd[2] as TransferableTypedData).materialize().asUint8List();
        final buf = bytes.isEmpty ? nullptr : calloc<Uint8>(bytes.length);
        final outWritten = calloc<Size>();
        try {
          if (bytes.isNotEmpty) {
            buf.asTypedList(bytes.length).setAll(0, bytes);
          }
          final status = bindings.writeOutputReport(
            devPtr,
            reportId,
            buf,
            bytes.length,
            outWritten,
          );
          if (status != 0) {
            parentPort.send(<Object>[
              'reply',
              id,
              <Object?>[status, lib.lastErrorMessage(), 0],
            ]);
          } else {
            parentPort.send(<Object>[
              'reply',
              id,
              <Object?>[0, '', outWritten.value],
            ]);
          }
        } finally {
          if (buf != nullptr) {
            calloc.free(buf);
          }
          calloc.free(outWritten);
        }
      } else if (op == 'sendFeature') {
        final reportId = cmd[1] as int;
        final bytes =
            (cmd[2] as TransferableTypedData).materialize().asUint8List();
        final buf = bytes.isEmpty ? nullptr : calloc<Uint8>(bytes.length);
        try {
          if (bytes.isNotEmpty) {
            buf.asTypedList(bytes.length).setAll(0, bytes);
          }
          final status = bindings.sendFeatureReport(
            devPtr,
            reportId,
            buf,
            bytes.length,
          );
          if (status != 0) {
            parentPort.send(<Object>[
              'reply',
              id,
              <Object?>[status, lib.lastErrorMessage()],
            ]);
          } else {
            parentPort.send(<Object>[
              'reply',
              id,
              const <Object?>[0, ''],
            ]);
          }
        } finally {
          if (buf != nullptr) {
            calloc.free(buf);
          }
        }
      } else if (op == 'getFeature') {
        final reportId = cmd[1] as int;
        final maxLength = cmd[2] as int;
        final buf = maxLength == 0 ? nullptr : calloc<Uint8>(maxLength);
        final outLen = calloc<Size>();
        try {
          final status = bindings.getFeatureReport(
            devPtr,
            reportId,
            buf,
            maxLength,
            outLen,
          );
          if (status != 0) {
            parentPort.send(<Object>[
              'reply',
              id,
              <Object?>[status, lib.lastErrorMessage(), null],
            ]);
          } else {
            final len = outLen.value;
            final t = len == 0
                ? null
                : TransferableTypedData.fromList(
                    <TypedData>[Uint8List.fromList(buf.asTypedList(len))],
                  );
            parentPort.send(<Object>[
              'reply',
              id,
              <Object?>[0, '', t],
            ]);
          }
        } finally {
          if (buf != nullptr) {
            calloc.free(buf);
          }
          calloc.free(outLen);
        }
      } else if (op == 'shutdown') {
        if (boundSink != nullptr) {
          bindings.inputSinkFree(boundSink);
          boundSink = nullptr;
        }
        if (devPtr != nullptr) {
          bindings.free(devPtr);
          devPtr = nullptr;
        }
        bindCb.close();
        writeOutputCb.close();
        sendFeatureCb.close();
        getFeatureCb.close();
        parentPort.send(<Object>[
          'reply',
          id,
          const <Object?>[0, ''],
        ]);
        inbox.close();
        return;
      }
    }
  }

  inbox.listen((dynamic message) {
    if (message is List<Object>) {
      queue.add(message);
      drain();
    }
  });
}
