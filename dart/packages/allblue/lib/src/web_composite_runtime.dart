import 'dart:async';

import 'package:allblue_core/allblue_core.dart';

/// Routes browser operations to their transport and merges discovery streams.
final class CompositeWebRuntime implements ALLBlueRuntime {
  CompositeWebRuntime({
    required FutureOr<ALLBlueRuntime> Function() ble,
    required FutureOr<ALLBlueRuntime> Function() usb,
    required FutureOr<ALLBlueRuntime> Function() serial,
  }) : _loaders = {
          Transport.ble: ble,
          Transport.usb: usb,
          Transport.serial: serial
        };

  final Map<Transport, FutureOr<ALLBlueRuntime> Function()> _loaders;
  final _drivers = <Transport, Future<ALLBlueRuntime>>{};

  Future<ALLBlueRuntime> _driver(Transport transport) async {
    final load = _loaders[transport];
    if (load == null) {
      throw ALLBlueUnsupportedException(
          'Unsupported browser transport: ${transport.name}');
    }
    final pending = _drivers.putIfAbsent(transport, () => Future.sync(load));
    try {
      return await pending;
    } catch (_) {
      _drivers.removeWhere(
          (key, value) => key == transport && identical(value, pending));
      rethrow;
    }
  }

  Iterable<Transport> _selected(Transport t) =>
      t == Transport.all ? _loaders.keys : [t];

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) async =>
      (await _driver(endpoint.transport)).open(endpoint);

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) async {
    final snapshots = await Future.wait(_selected(transport).map((t) async {
      try {
        return await (await _driver(t)).devices(transport: t, filter: filter);
      } on ALLBlueUnsupportedException {
        if (transport != Transport.all) rethrow;
        return const <ALLBlueDevice>[];
      }
    }));
    return [for (final devices in snapshots) ...devices];
  }

  @override
  Stream<ALLBlueDevice> discover({
    Transport transport = Transport.all,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    final controller = StreamController<ALLBlueDevice>();
    final subscriptions = <StreamSubscription<ALLBlueDevice>>[];
    final selected = _selected(transport);
    var remaining = selected.length;
    var cancelled = false;

    void done() {
      if (--remaining == 0 && !cancelled) unawaited(controller.close());
    }

    void error(Object error, StackTrace stack) {
      if (!cancelled &&
          !(transport == Transport.all &&
              error is ALLBlueUnsupportedException)) {
        controller.addError(error, stack);
      }
    }

    Future<void> start(Transport t) async {
      try {
        final driver = await _driver(t);
        if (cancelled) return;
        final stream = driver.discover(
            transport: t, filter: filter, queueCapacity: queueCapacity);
        final sub = stream.listen(controller.add, onError: error, onDone: done);
        subscriptions.add(sub);
        if (controller.isPaused) sub.pause();
      } catch (e, stack) {
        error(e, stack);
        done();
      }
    }

    controller.onListen = () {
      for (final t in selected) {
        unawaited(start(t));
      }
    };
    controller.onPause = () {
      for (final sub in subscriptions) {
        sub.pause();
      }
    };
    controller.onResume = () {
      for (final sub in subscriptions) {
        sub.resume();
      }
    };
    controller.onCancel = () async {
      cancelled = true;
      await Future.wait(subscriptions.map((sub) => sub.cancel()));
    };
    return controller.stream;
  }
}
