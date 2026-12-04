part of 'dart_tcp_channel.dart';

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
