part of 'custom_channel.dart';

final class _Reader {
  _Reader(this.size, this.exact);
  final int size;
  final bool exact;
  final data = BytesBuilder(copy: false);
  final done = Completer<Uint8List>();
  Timer? timer;
}

final class _ReceiveBuffer {
  _ReceiveBuffer(int size)
      : capacity = size == 0 ? 65536 : math.max(1024, size);
  final int capacity;
  final buffer = ListQueue<int>();
  final readers = ListQueue<_Reader>();
  bool closed = false;

  void push(Uint8List bytes) {
    buffer.addAll(bytes);
    _drain();
    while (buffer.length > capacity) {
      buffer.removeFirst();
    }
  }

  Uint8List take(int limit) {
    if (limit < 0) throw const ALLBlueInvalidArgException('Negative read size');
    if (closed && buffer.isEmpty && limit > 0) {
      throw const ALLBlueDisconnectedException('Driver disconnected');
    }
    final bytes = Uint8List(math.min(limit, buffer.length));
    for (var i = 0; i < bytes.length; i++) {
      bytes[i] = buffer.removeFirst();
    }
    return bytes;
  }

  Future<Uint8List> read(int size, bool exact, Duration timeout) async {
    if (size < 0 || timeout.isNegative) {
      throw const ALLBlueInvalidArgException('Invalid read size or timeout');
    }
    if (size == 0) return Uint8List(0);
    final reader = _Reader(size, exact);
    readers.add(reader);
    _drain();
    if (!reader.done.isCompleted) {
      reader.timer = Timer(timeout, () {
        readers.remove(reader);
        reader.done.completeError(
            const ALLBlueTimeoutException('Custom read timed out'));
        _drain();
      });
    }
    return reader.done.future;
  }

  void end() {
    closed = true;
    _drain();
  }

  void _drain() {
    while (readers.isNotEmpty) {
      final r = readers.first;
      if (buffer.isNotEmpty) {
        r.data.add(take(r.size - r.data.length));
        if (!r.exact || r.data.length == r.size) {
          r.done.complete(r.data.takeBytes());
        }
      }
      if (!r.done.isCompleted) {
        if (!closed) return;
        r.done.completeError(
            const ALLBlueDisconnectedException('Driver disconnected'));
      }
      readers.removeFirst();
      r.timer?.cancel();
    }
  }
}

Stream<Uint8List> _watchBytes(Stream<ALLBluePacket> packets, int capacity) {
  if (capacity <= 0) {
    throw const ALLBlueInvalidArgException('Invalid watch capacity');
  }
  late StreamController<Uint8List> controller;
  StreamSubscription<ALLBluePacket>? source;
  final pending = ListQueue<Uint8List>();
  var queued = 0;
  void drain() {
    while (!controller.isClosed && !controller.isPaused && pending.isNotEmpty) {
      final next = pending.removeFirst();
      queued -= next.length;
      controller.add(next);
    }
  }

  controller = StreamController<Uint8List>(
      sync: true,
      onListen: () {
        source = packets.listen((p) {
          if (controller.isClosed || p.kind == PacketKind.flowControl) return;
          final data = Uint8List.fromList(p.data);
          if (controller.isPaused && queued + data.length > capacity) {
            controller.addError(
                const ALLBlueIoException('Custom byte watcher overflow'));
            pending.clear();
            unawaited(source?.cancel());
            unawaited(controller.close());
            return;
          }
          pending.add(data);
          queued += data.length;
          drain();
        }, onDone: () {
          while (pending.isNotEmpty) {
            controller.add(pending.removeFirst());
          }
          unawaited(controller.close());
        });
      },
      onResume: drain,
      onCancel: () => source?.cancel());
  return controller.stream;
}
