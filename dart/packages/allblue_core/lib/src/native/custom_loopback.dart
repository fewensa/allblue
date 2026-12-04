import 'dart:async';
import 'dart:collection';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../channel.dart';
import '../connection_state.dart';
import '../exception.dart';
import '../write_mode.dart';
import '../write_report.dart';
import 'bindings.dart';
import 'ffi_channel.dart';
import 'library_loader.dart';
import 'worker_start.dart';
import 'write_report.dart';

/// Deterministic hardware-free loopback channel backed by `allblue_open_custom`.
///
/// The custom C driver vtable (`on_bind_sink`, `max_packet_size`,
/// `is_write_ready`, `write_packet`) runs inside a dedicated driver Isolate so
/// all `NativeCallable.isolateLocal` driver callbacks execute on their owning
/// thread while the caller Isolate stays non-blocking for `pushData`,
/// `pushFlowControl`, `watch()`, and `CustomFlowConfig` callbacks.
final class CustomLoopbackChannel
    implements
        ALLBluePacketChannel,
        DisconnectReasonChannel,
        WriteReportingChannel {
  CustomLoopbackChannel._({
    required FfiALLBlueChannel inner,
    required Pointer<AllblueCustomSink> sink,
    required Pointer<Uint32> mtuCell,
    required Pointer<Uint8> readyCell,
    required StreamController<Uint8List> writtenController,
    required List<Uint8List> recordedWrites,
  })  : _inner = inner,
        _sink = sink,
        _mtuCell = mtuCell,
        _readyCell = readyCell,
        _writtenController = writtenController,
        _recordedWrites = recordedWrites;

  final FfiALLBlueChannel _inner;
  Pointer<AllblueCustomSink> _sink;
  Pointer<Uint32> _mtuCell;
  Pointer<Uint8> _readyCell;
  final StreamController<Uint8List> _writtenController;
  final List<Uint8List> _recordedWrites;
  bool _closed = false;

  /// Stream of every outbound packet emitted by `write_packet` on the driver.
  Stream<Uint8List> get writtenPackets => _writtenController.stream;

  /// Unmodifiable snapshot of every outbound packet written so far.
  List<Uint8List> get recordedWrites =>
      List<Uint8List>.unmodifiable(_recordedWrites);

  /// Opens a real `allblue_channel_t` via `allblue_open_custom`.
  static Future<CustomLoopbackChannel> open({
    int maxPacketSize = 20,
    int ringCapacity = 65536,
    WriteMode writeMode = WriteMode.chunked,
    bool echoWrites = false,
    bool initialWriteReady = true,
  }) async {
    if (maxPacketSize <= 0) {
      throw const ALLBlueInvalidArgException('maxPacketSize must be positive');
    }
    final mtuCell = calloc<Uint32>()..value = maxPacketSize;
    final readyCell = calloc<Uint8>()..value = initialWriteReady ? 1 : 0;

    final readyCompleter = Completer<_DriverOpenReply>();
    final pendingCommands = <int, Completer<Object?>>{};
    var nextCmdId = 1;

    final writtenController = StreamController<Uint8List>.broadcast();
    final recordedWrites = <Uint8List>[];

    final parentPort = ReceivePort();
    late final StreamSubscription<dynamic> parentSub;
    ALLBlueInternalException? terminalError;
    parentSub = parentPort.listen((dynamic message) {
      final failure = workerFailure(message);
      if (failure != null) {
        terminalError ??= failure;
        if (!readyCompleter.isCompleted) readyCompleter.completeError(failure);
        for (final call in pendingCommands.values) {
          call.completeError(failure);
        }
        pendingCommands.clear();
        return;
      }
      if (message is List && message.isNotEmpty) {
        final kind = message[0];
        if (kind == 'ready' && !readyCompleter.isCompleted) {
          readyCompleter.complete(
            _DriverOpenReply(
              sendPort: message[1] as SendPort?,
              chAddress: message[2] as int,
              sinkAddress: message[3] as int,
              status: message[4] as int,
              errorMessage: message[5] as String,
            ),
          );
          return;
        }
        if (kind == 'packet') {
          final bytes =
              (message[1] as TransferableTypedData).materialize().asUint8List();
          recordedWrites.add(bytes);
          if (!writtenController.isClosed) {
            writtenController.add(bytes);
          }
          return;
        }
        if (kind == 'reply' && message.length == 3) {
          final id = message[1] as int;
          pendingCommands.remove(id)?.complete(message[2]);
          return;
        }
      }
    });

    late final _DriverOpenReply reply;
    try {
      reply = await startWorker(
        _customDriverIsolateMain,
        <Object>[
          parentPort.sendPort,
          mtuCell.address,
          readyCell.address,
          ringCapacity,
          writeMode.code,
          echoWrites,
        ],
        'allblue-custom-loopback',
        parentPort.sendPort,
        readyCompleter,
      );
      if (reply.status != 0 || reply.sendPort == null) {
        throw ALLBlueException.fromStatus(reply.status, reply.errorMessage);
      }
    } catch (_) {
      await parentSub.cancel();
      parentPort.close();
      await writtenController.close();
      calloc.free(mtuCell);
      calloc.free(readyCell);
      rethrow;
    }

    final driverSendPort = reply.sendPort!;
    final sinkPtr = Pointer<AllblueCustomSink>.fromAddress(reply.sinkAddress);

    Future<Object?> sendDriverCmd(List<Object> payload) {
      final error = terminalError;
      if (error != null) return Future.error(error);
      final id = nextCmdId++;
      final completer = Completer<Object?>();
      pendingCommands[id] = completer;
      driverSendPort.send(<Object>[id, payload]);
      return completer.future;
    }

    late final CustomLoopbackChannel loopback;

    final inner = FfiALLBlueChannel.fromAddress(
      reply.chAddress,
      customHooks: CustomChannelHooks(
        report: sendDriverCmd,
        maxPacketSize: () => loopback._closed ? 0 : loopback._mtuCell.value,
        write: (Uint8List data, int modeCode) async {
          final transferable =
              TransferableTypedData.fromList(<TypedData>[data]);
          final raw =
              (await sendDriverCmd(<Object>['write', transferable, modeCode]))!
                  as List<Object?>;
          final status = raw[0]! as int;
          if (status != 0) {
            throw ALLBlueException.fromStatus(status, raw[1]! as String);
          }
        },
        onBeforeClose: () async {
          loopback._closed = true;
          loopback._sink = nullptr;
        },
        onReleaseChannel: () async {
          try {
            await sendDriverCmd(const <Object>['shutdown']);
          } finally {
            await parentSub.cancel();
            parentPort.close();
            if (!writtenController.isClosed) {
              await writtenController.close();
            }
            if (loopback._mtuCell != nullptr) {
              calloc.free(loopback._mtuCell);
              loopback._mtuCell = nullptr;
            }
            if (loopback._readyCell != nullptr) {
              calloc.free(loopback._readyCell);
              loopback._readyCell = nullptr;
            }
          }
        },
      ),
    );

    loopback = CustomLoopbackChannel._(
      inner: inner,
      sink: sinkPtr,
      mtuCell: mtuCell,
      readyCell: readyCell,
      writtenController: writtenController,
      recordedWrites: recordedWrites,
    );
    return loopback;
  }

  /// Pushes inbound payload bytes into both Track A (`watch()`) and Track B.
  void pushData(Uint8List data) {
    if (_closed || _sink == nullptr) {
      throw const ALLBlueDisconnectedException('Loopback channel is closed');
    }
    final buf = data.isEmpty ? nullptr : calloc<Uint8>(data.length);
    try {
      if (data.isNotEmpty) {
        buf.asTypedList(data.length).setAll(0, data);
      }
      AllblueNativeLibrary.instance.bindings.customSinkPushData(
        _sink,
        buf,
        data.length,
      );
    } finally {
      if (buf != nullptr) {
        calloc.free(buf);
      }
    }
  }

  /// Pushes an inbound flow-control frame (IVT FF03 or CustomFlow = 1000).
  void pushFlowControl(Uint8List frame) {
    if (_closed || _sink == nullptr) {
      throw const ALLBlueDisconnectedException('Loopback channel is closed');
    }
    final buf = frame.isEmpty ? nullptr : calloc<Uint8>(frame.length);
    try {
      if (frame.isNotEmpty) {
        buf.asTypedList(frame.length).setAll(0, frame);
      }
      AllblueNativeLibrary.instance.bindings.customSinkPushFlowControl(
        _sink,
        buf,
        frame.length,
      );
    } finally {
      if (buf != nullptr) {
        calloc.free(buf);
      }
    }
  }

  /// Signals OS/driver write readiness without blocking.
  void notifyWriteReady() {
    if (_closed || _sink == nullptr) {
      return;
    }
    AllblueNativeLibrary.instance.bindings.customSinkNotifyWriteReady(_sink);
  }

  /// Updates the loopback driver's write-ready flag (and notifies when `true`).
  void setWriteReady(bool ready) {
    if (_closed || _readyCell == nullptr) {
      return;
    }
    _readyCell.value = ready ? 1 : 0;
    if (ready) {
      notifyWriteReady();
    }
  }

  /// Dynamically updates the simulated transport MTU.
  void setMaxPacketSize(int mtu) {
    if (mtu <= 0) {
      throw const ALLBlueInvalidArgException('mtu must be positive');
    }
    if (_closed || _mtuCell == nullptr) {
      return;
    }
    _mtuCell.value = mtu;
  }

  /// Emits a connection state transition into the native channel.
  void notifyState(ConnectionState nextState) {
    if (_closed || _sink == nullptr) {
      return;
    }
    AllblueNativeLibrary.instance.bindings.customSinkNotifyState(
      _sink,
      nextState.code,
    );
  }

  // Delegate all 11 ALLBlueChannel members to _inner.
  @override
  ConnectionState get state => _inner.state;

  @override
  DisconnectReason? get disconnectReason => _inner.disconnectReason;

  @override
  int get maxPacketSize => _inner.maxPacketSize;

  @override
  Future<WriteReport> writeReport(Uint8List data,
          {WriteMode mode = WriteMode.defaultMode,
          void Function()? onSubmitted}) =>
      _inner.writeReport(data, mode: mode, onSubmitted: onSubmitted);
  @override
  Future<void> cancelWrites() => _inner.cancelWrites();

  @override
  Future<void> write(Uint8List data,
          {WriteMode mode = WriteMode.defaultMode}) =>
      _inner.write(data, mode: mode);

  @override
  Future<Uint8List> read({
    int maxBytes = 4096,
    Duration timeout = const Duration(seconds: 2),
  }) =>
      _inner.read(maxBytes: maxBytes, timeout: timeout);

  @override
  Future<Uint8List> readExact(
    int length, {
    Duration timeout = const Duration(seconds: 2),
  }) =>
      _inner.readExact(length, timeout: timeout);

  @override
  Future<Uint8List> tryRead({int maxBytes = 4096}) =>
      _inner.tryRead(maxBytes: maxBytes);

  @override
  Future<void> clearReadBuffer() => _inner.clearReadBuffer();

  @override
  Stream<Uint8List> watch({int queueCapacity = 65536}) =>
      _inner.watch(queueCapacity: queueCapacity);

  @override
  Stream<ALLBluePacket> watchPackets() => _inner.watchPackets();

  @override
  Stream<ConnectionState> watchState() => _inner.watchState();

  @override
  Future<void> setCustomFlow(CustomFlowConfig? config) =>
      _inner.setCustomFlow(config);

  @override
  Future<void> close() => _inner.close();
}

final class _DriverOpenReply {
  const _DriverOpenReply({
    required this.sendPort,
    required this.chAddress,
    required this.sinkAddress,
    required this.status,
    required this.errorMessage,
  });

  final SendPort? sendPort;
  final int chAddress;
  final int sinkAddress;
  final int status;
  final String errorMessage;
}

void _customDriverIsolateMain(List<Object> init) {
  final parentPort = init[0] as SendPort;
  final mtuCell = Pointer<Uint32>.fromAddress(init[1] as int);
  final readyCell = Pointer<Uint8>.fromAddress(init[2] as int);
  final ringCapacity = init[3] as int;
  final writeMode = init[4] as int;
  final echoWrites = init[5] as bool;

  final lib = AllblueNativeLibrary.instance;
  final bindings = lib.bindings;

  Pointer<AllblueCustomSink> boundSink = nullptr;

  final bindSinkCb = NativeCallable<AllblueCustomBindSinkNative>.isolateLocal(
    (Pointer<Void> ctx, Pointer<AllblueCustomSink> sink) {
      boundSink = sink;
    },
  );
  final maxPacketCb = NativeCallable<AllblueCustomMaxPacketNative>.isolateLocal(
    (Pointer<Void> ctx) => mtuCell.value,
    exceptionalReturn: 0,
  );
  final writeReadyCb =
      NativeCallable<AllblueCustomWriteReadyNative>.isolateLocal(
    (Pointer<Void> ctx) => readyCell.value,
    exceptionalReturn: 0,
  );
  final writePacketCb =
      NativeCallable<AllblueCustomWritePacketNative>.isolateLocal(
    (
      Pointer<Void> ctx,
      Pointer<Uint8> data,
      int len,
      Pointer<Size> outWritten,
    ) {
      final copy = (data == nullptr || len == 0)
          ? Uint8List(0)
          : Uint8List.fromList(data.asTypedList(len));
      if (outWritten != nullptr) {
        outWritten.value = len;
      }
      parentPort.send(<Object>[
        'packet',
        TransferableTypedData.fromList(<TypedData>[copy]),
      ]);
      if (echoWrites && boundSink != nullptr && len > 0) {
        bindings.customSinkPushData(boundSink, data, len);
      }
      return 0;
    },
    exceptionalReturn: -10,
  );

  final vtable = calloc<AllblueCustomDriverVtable>();
  final outCh = calloc<Pointer<AllblueChannel>>();
  var openStatus = -10;
  var openError = '';
  Pointer<AllblueChannel> chPtr = nullptr;

  try {
    vtable.ref
      ..structSize = sizeOf<AllblueCustomDriverVtable>()
      ..driverCtx = nullptr
      ..onBindSink = bindSinkCb.nativeFunction
      ..maxPacketSize = maxPacketCb.nativeFunction
      ..isWriteReady = writeReadyCb.nativeFunction
      ..writePacket = writePacketCb.nativeFunction
      ..close = nullptr
      ..destroy = nullptr;

    openStatus = bindings.openCustom(vtable, ringCapacity, writeMode, outCh);
    if (openStatus != 0) {
      openError = lib.lastErrorMessage();
    } else {
      chPtr = outCh.value;
    }
  } finally {
    calloc.free(vtable);
    calloc.free(outCh);
  }

  if (openStatus != 0) {
    if (boundSink != nullptr) {
      bindings.customSinkFree(boundSink);
      boundSink = nullptr;
    }
    bindSinkCb.close();
    maxPacketCb.close();
    writeReadyCb.close();
    writePacketCb.close();
    parentPort.send(<Object?>['ready', null, 0, 0, openStatus, openError]);
    return;
  }

  final inbox = ReceivePort();
  parentPort.send(<Object?>[
    'ready',
    inbox.sendPort,
    chPtr.address,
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
        parentPort.send(<Object>['reply', id, executePreparedWrite(cmd)]);
      } else if (op == 'write') {
        final bytes =
            (cmd[1] as TransferableTypedData).materialize().asUint8List();
        final mode = cmd[2] as int;
        final buf = bytes.isEmpty ? nullptr : calloc<Uint8>(bytes.length);
        try {
          if (bytes.isNotEmpty) {
            buf.asTypedList(bytes.length).setAll(0, bytes);
          }
          final status = bindings.channelWrite(chPtr, buf, bytes.length, mode);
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
              const <Object?>[0, '']
            ]);
          }
        } finally {
          if (buf != nullptr) {
            calloc.free(buf);
          }
        }
      } else if (op == 'shutdown') {
        if (boundSink != nullptr) {
          bindings.customSinkFree(boundSink);
          boundSink = nullptr;
        }
        if (chPtr != nullptr) {
          bindings.channelFree(chPtr);
          chPtr = nullptr;
        }
        bindSinkCb.close();
        maxPacketCb.close();
        writeReadyCb.close();
        writePacketCb.close();
        parentPort.send(<Object>[
          'reply',
          id,
          const <Object?>[0, '']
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
