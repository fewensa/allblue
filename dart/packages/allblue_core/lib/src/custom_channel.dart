import 'dart:async';
import 'dart:collection';
import 'dart:math' as math;
import 'dart:typed_data';

import 'ble_channel.dart';
import 'channel.dart';
import 'connection_state.dart';
import 'custom_driver.dart';
import 'endpoint.dart';
import 'exception.dart';
import 'open_retry.dart';
import 'write_mode.dart';
import 'write_report.dart';

part 'custom_receive.dart';

final _inUse = Expando<bool>('custom driver ownership');

Future<ALLBlueChannel> openCustomDriver(CustomEndpoint endpoint, {OpenRetry? retry, OpenCancelToken? cancelToken}) {
  if (retry == null && cancelToken == null) return _attachDriver(endpoint);
  return HostOpenScope.run(retry, cancelToken, () => _attachDriver(endpoint));
}

Future<ALLBlueChannel> _attachDriver(CustomEndpoint endpoint) async {
  final driver = endpoint.driver;
  if (endpoint.ringCapacity < 0 || driver.maxPacketSize < 1) {
    throw const ALLBlueInvalidArgException('Invalid custom driver capacity');
  }
  Future<ALLBlueChannel> attach() async {
    if (_inUse[driver] == true) {
      throw const ALLBlueBusyException('Driver attached or transferred');
    }
    final channel = driver is CustomGattDriver
        ? _GattChannel(endpoint, driver as CustomGattDriver)
        : _CustomChannel(endpoint);
    _inUse[driver] = true;
    try {
      await driver.attach(channel);
      channel._requireOpen();
      return channel;
    } catch (error, stack) {
      await channel.close();
      if (error is TransientOpenFailure &&
          (endpoint.ownership == DriverOwnership.transferred ||
              HostOpenScope.current == null)) {
        throw error.cause;
      }
      Error.throwWithStackTrace(error, stack);
    }
  }

  final scope = HostOpenScope.current;
  return scope == null ? attach() : scope.acquire(attach);
}

class _CustomChannel
    implements
        CustomDriverSink,
        ALLBluePacketChannel,
        DisconnectReasonChannel,
        WriteReportingChannel {
  _CustomChannel(this.endpoint) : _rx = _ReceiveBuffer(endpoint.ringCapacity);
  final CustomEndpoint endpoint;
  CustomDriver get driver => endpoint.driver;
  final _ReceiveBuffer _rx;
  final _packets = StreamController<ALLBluePacket>.broadcast();
  final _states = StreamController<ConnectionState>.broadcast();
  final _writes = ChannelWriteQueue();
  final _ended = StreamController<void>.broadcast(sync: true);
  final _flowChanged = StreamController<void>.broadcast();
  CustomFlowConfig? _flow;
  int _credits = 0, _peerMtu = 0;
  Future<void>? _closing;
  @override
  DisconnectReason? disconnectReason;
  @override
  ConnectionState get state => disconnectReason == null
      ? ConnectionState.connected
      : ConnectionState.disconnected;
  @override
  int get maxPacketSize => driver.maxPacketSize;
  void _requireOpen() {
    if (disconnectReason != null) {
      throw const ALLBlueDisconnectedException('Custom connection ended');
    }
  }

  @override
  void bytes(Uint8List data) => packet(ALLBluePacket(data));
  @override
  void packet(ALLBluePacket packet) {
    if (disconnectReason != null) return;
    final data = Uint8List.fromList(packet.data);
    _packets.add(ALLBluePacket(data,
        kind: packet.kind,
        serviceUuid: packet.serviceUuid,
        characteristicUuid: packet.characteristicUuid,
        source: packet.source,
        remoteIp: packet.remoteIp,
        remotePort: packet.remotePort));
    if (packet.kind == PacketKind.flowControl) {
      final decision = _flow?.parsePacket(data) ?? _ivtFlow(data);
      _credits = math.max(0, _credits + decision.creditDelta);
      final mtu = decision.newMtu;
      if (mtu != null && mtu > 0) _peerMtu = mtu;
      _flowChanged.add(null);
    } else {
      _rx.push(data);
    }
  }

  FlowDecision _ivtFlow(Uint8List bytes) {
    if (bytes.length >= 2 && bytes[0] == 1) {
      return FlowDecision(creditDelta: bytes[1]);
    }
    if (bytes.length >= 3 && bytes[0] == 2) {
      return FlowDecision(newMtu: bytes[1] | bytes[2] << 8);
    }
    return const FlowDecision();
  }

  @override
  void disconnect(DisconnectReason reason) {
    if (disconnectReason != null) return;
    disconnectReason = reason;
    _writes.stop(const ALLBlueDisconnectedException('Custom connection ended'));
    _rx.end();
    _states.add(ConnectionState.disconnected);
    _ended.add(null);
    unawaited(_ended.close());
    unawaited(_packets.close());
    unawaited(_states.close());
    unawaited(_flowChanged.close());
  }

  @override
  Future<void> close() {
    final closing = _closing;
    if (closing != null) return closing;
    final done = Completer<void>();
    _closing = done.future;
    disconnect(const DisconnectReason(DisconnectKind.localClose));
    done.complete(_release());
    return done.future;
  }

  Future<void> _release() async {
    try {
      await driver.detach(this);
    } finally {
      if (endpoint.ownership == DriverOwnership.transferred) {
        await driver.close();
      } else {
        await _writes.idle;
        _inUse[driver] = null;
      }
    }
  }

  @override
  Stream<ConnectionState> watchState() => _states.stream;
  @override
  Stream<ALLBluePacket> watchPackets() =>
      _packets.stream.map((p) => ALLBluePacket(Uint8List.fromList(p.data),
          kind: p.kind,
          remoteIp: p.remoteIp,
          remotePort: p.remotePort,
          characteristicUuid: p.characteristicUuid,
          serviceUuid: p.serviceUuid,
          source: p.source));
  @override
  Stream<Uint8List> watch({int queueCapacity = 65536}) =>
      _watchBytes(_packets.stream, queueCapacity);
  @override
  Future<Uint8List> read(
          {int maxBytes = 4096,
          Duration timeout = const Duration(seconds: 2)}) =>
      _rx.read(maxBytes, false, timeout);
  @override
  Future<Uint8List> readExact(int length,
          {Duration timeout = const Duration(seconds: 2)}) =>
      _rx.read(length, true, timeout);
  @override
  Future<Uint8List> tryRead({int maxBytes = 4096}) async => _rx.take(maxBytes);
  @override
  Future<void> clearReadBuffer() async => _rx.buffer.clear();

  @override
  Future<void> setCustomFlow(CustomFlowConfig? config) async {
    _requireOpen();
    _flow = config;
    _credits = config?.initialCredits ?? 0;
    _peerMtu = config?.initialMtu ?? 0;
    _flowChanged.add(null);
  }

  @override
  Future<void> write(Uint8List data,
          {WriteMode mode = WriteMode.defaultMode}) async =>
      (await writeReport(data, mode: mode)).throwIfFailed();
  @override
  Future<void> cancelWrites() async {
    _writes.cancel();
    if (!_flowChanged.isClosed) _flowChanged.add(null);
  }

  @override
  Future<WriteReport> writeReport(Uint8List data,
          {WriteMode mode = WriteMode.defaultMode,
          void Function()? onSubmitted}) =>
      _writes.run(data, (bytes, progress) => _send(bytes, mode, progress),
          confirmation: driver.confirmation,
          observesSubmission: driver.observesSubmission,
          onSubmitted: onSubmitted);

  Future<void> _send(
      Uint8List bytes, WriteMode mode, WriteProgress progress) async {
    _requireOpen();
    if (mode == WriteMode.defaultMode) mode = endpoint.writeMode;
    final whole = driver.framing == DriverFraming.datagram ||
        mode == WriteMode.singlePacket;
    if (whole && bytes.length > maxPacketSize) {
      throw const ALLBluePacketTooBigException(
          'Payload exceeds single packet limit');
    }
    final flow = mode == WriteMode.customFlow || mode == WriteMode.ivtFf03;
    var offset = 0;
    do {
      _requireOpen();
      progress.check();
      while (flow && _credits == 0) {
        if (mode == WriteMode.customFlow && _flow == null) {
          throw const ALLBlueInvalidArgException('Missing flow parser');
        }
        await _flowChanged.stream.first;
        progress.check();
      }
      final limit = flow && _peerMtu > 0
          ? math.min(_peerMtu, maxPacketSize)
          : maxPacketSize;
      if (limit <= 0 || (whole && bytes.length > limit)) {
        throw const ALLBluePacketTooBigException(
            'Driver packet limit exceeded');
      }
      final end = math.min(bytes.length, offset + limit);
      final packet = Uint8List.sublistView(bytes, offset, end);
      if (flow) _credits--;
      final op = _PacketWrite(progress, packet.length);
      try {
        if (!driver.observesSubmission) {
          progress.submit(packet.length);
          progress.ambiguousSubmission();
        }
        final confirmed = await driver.writePacket(packet, op);
        progress.confirm(confirmed);
        if (!driver.observesSubmission && confirmed == packet.length) {
          progress.knownSubmission();
        }
        if (confirmed != packet.length) {
          throw const ALLBlueIoException('Incomplete custom transfer');
        }
      } on FrameWriteFailure catch (failure) {
        progress.confirm(failure.confirmedBytes);
        throw failure.error;
      } finally {
        op.finished = true;
      }
      offset = end;
    } while (offset < bytes.length);
  }
}

final class _PacketWrite implements CustomPacketWrite {
  _PacketWrite(this.progress, this.length);
  final WriteProgress progress;
  final int length;
  bool finished = false, didSubmit = false;
  @override
  bool get isCancelled => progress.isCancelled;
  @override
  Future<void> get cancelled => progress.cancelled;
  @override
  void submitted() {
    if (finished || didSubmit || isCancelled || !progress.observesSubmission) {
      return;
    }
    didSubmit = true;
    progress.submit(length);
    progress.submitted();
  }
}

final class _GattChannel extends _CustomChannel implements BleChannel {
  _GattChannel(super.endpoint, this.gatt);
  final CustomGattDriver gatt;
  Future<T> _query<T>(Future<T> Function() call) async {
    _requireOpen();
    final result = Completer<T>();
    final sub = _ended.stream.listen((_) {
      if (!result.isCompleted) {
        result.completeError(
            const ALLBlueDisconnectedException('Custom GATT connection ended'));
      }
    });
    try {
      unawaited(Future.sync(call).then<void>((value) {
        if (!result.isCompleted) result.complete(value);
      }, onError: (Object error, StackTrace stack) {
        if (!result.isCompleted) result.completeError(error, stack);
      }));
      return await result.future;
    } finally {
      await sub.cancel();
    }
  }

  @override
  Future<Uint8List> readCharacteristic(String characteristicUuid,
          {String? serviceUuid,
          Duration timeout = const Duration(seconds: 2)}) =>
      _query(() => gatt
          .readCharacteristic(characteristicUuid,
              serviceUuid: serviceUuid, timeout: timeout)
          .timeout(timeout,
              onTimeout: () =>
                  throw const ALLBlueTimeoutException('GATT read timed out'))
          .then(Uint8List.fromList));
  @override
  Future<BleMtu> mtu() => _query(() async => _limits(await gatt.mtu()));

  BleMtu _limits(BleMtu host) {
    final peer = _peerMtu > 0 ? _peerMtu : host.peerLimit;
    final effective = host.effectivePayload;
    return BleMtu(
        attMtu: host.attMtu,
        maxWritePayload: host.maxWritePayload,
        peerLimit: peer,
        effectivePayload: peer == null || effective == null
            ? effective
            : math.min(peer, effective));
  }

  @override
  Future<BleProfileInfo> profileInfo() => _query(gatt.profileInfo);
  @override
  Stream<BleMtu> watchMtu() {
    late StreamController<BleMtu> controller;
    StreamSubscription<BleMtu>? source;
    StreamSubscription<void>? end, flow;
    BleMtu? latest, previous;
    void update() {
      final host = latest;
      if (host == null || controller.isClosed) return;
      final value = _limits(host);
      final last = previous;
      if (last != null &&
          last.attMtu == value.attMtu &&
          last.maxWritePayload == value.maxWritePayload &&
          last.peerLimit == value.peerLimit &&
          last.effectivePayload == value.effectivePayload) {
        return;
      }
      previous = value;
      controller.add(value);
    }

    Future<void> stop() async {
      await source?.cancel();
      await end?.cancel();
      await flow?.cancel();
    }

    controller = StreamController<BleMtu>(
        onListen: () {
          if (disconnectReason != null) {
            unawaited(controller.close());
            return;
          }
          end = _ended.stream.listen((_) {
            unawaited(stop());
            unawaited(controller.close());
          });
          flow = _flowChanged.stream.listen((_) => update());
          try {
            source = gatt.watchMtu().listen(
                (value) {
                  latest = value;
                  update();
                },
                onError: controller.addError,
                onDone: () {
                  unawaited(stop());
                  unawaited(controller.close());
                });
          } catch (error, stack) {
            controller.addError(error, stack);
            unawaited(stop());
            unawaited(controller.close());
          }
        },
        onCancel: stop);
    return controller.stream;
  }
}
