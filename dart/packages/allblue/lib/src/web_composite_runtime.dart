import 'dart:async';

import 'package:allblue_ble/allblue_ble.dart' show BleWebDriver;
import 'package:allblue_core/allblue_core.dart';

/// Routes browser operations to their transport and merges discovery streams.
final class CompositeWebRuntime implements ALLBlueRuntime, TransportCapabilitiesRuntime, DiscoveryStateRuntime, ALLBlueAccessRuntime, InteractiveDiscoveryRuntime {
  CompositeWebRuntime({
    this.access,
    this.capabilities,
    required FutureOr<ALLBlueRuntime> Function() ble,
    required FutureOr<ALLBlueRuntime> Function() usb,
    required FutureOr<ALLBlueRuntime> Function() serial,
  }) : _loaders = {
          Transport.ble: ble,
          Transport.usb: usb,
          Transport.serial: serial
        };

  final Set<Transport> Function()? capabilities;

  @override
  Set<Transport> get supportedTransports => capabilities?.call() ?? _loaders.keys.toSet();

  ALLBlueUnsupportedException _unsupported(Transport transport) =>
      ALLBlueUnsupportedException(transport == Transport.all
          ? 'No transports are supported in this browser'
          : "Transport '${transport.name}' is not supported in this browser");

  final Future<AccessResult> Function(AccessRequest request, bool interactive)? access;

  @override
  Future<AccessResult> accessStatus(AccessRequest request) =>
      _access(request, false);

  @override
  Future<AccessResult> requestAccess(AccessRequest request) =>
      _access(request, true);

  Future<AccessResult> _access(AccessRequest request, bool interactive) {
    if (request.operation == AccessOperation.localNetwork) {
      return Future.value(const AccessResult(AccessStatus.unsupported));
    }
    final available = supportedTransports;
    final transport = request.transport;
    if (transport == Transport.all ? available.isEmpty : !available.contains(transport)) {
      return Future.value(AccessResult(AccessStatus.unsupported, _unsupported(transport).message));
    }
    final provider = access;
    if (provider != null) return provider(request, interactive);
    return Future.value(const AccessResult(AccessStatus.unknown, 'Custom driver exposes no access query'));
  }

  final Map<Transport, FutureOr<ALLBlueRuntime> Function()> _loaders;
  final _activity = WebDiscoveryState();
  final _drivers = <Transport, Future<ALLBlueRuntime>>{};

  Future<ALLBlueRuntime> _driver(Transport transport) async {
    final load = _loaders[transport];
    if (load == null || !supportedTransports.contains(transport)) {
      throw _unsupported(transport);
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
      t == Transport.all ? supportedTransports : [t];

  Future<void> _requireDiscovery(Transport transport) async {
    if (transport != Transport.all) {
      await _driver(transport);
      return;
    }
    for (final t in _selected(transport)) {
      try {
        await _driver(t);
        return;
      } on ALLBlueUnsupportedException {
        continue;
      }
    }
    throw const ALLBlueUnsupportedException('No browser discovery transport is available');
  }

  @override
  Future<bool> isDiscovering(Transport transport) async {
    await _requireDiscovery(transport);
    return _activity.isActive(transport);
  }

  @override
  Stream<bool> watchDiscoveryState(Transport transport) async* {
    await _requireDiscovery(transport);
    yield* _activity.watch(transport);
  }

  @override
  Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint) {
    Future<ALLBlueChannel> attempt() async => (await _driver(endpoint.transport)).open(endpoint);
    return HostOpenScope.current != null ? attempt() : HostOpenScope.run(null, null, attempt);
  }

  @override
  Future<List<ALLBlueDevice>> devices({
    Transport transport = Transport.all,
    DeviceFilter? filter,
  }) async {
    if (_selected(transport).isEmpty) throw _unsupported(transport);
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
  Stream<ALLBlueDevice> discoverWithAccess({
    required Transport transport,
    required bool interactive,
    DeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    if (access != null && interactive && transport == Transport.ble) {
      final end = _activity.begin(transport);
      final selected = requestAccess(AccessRequest.select(const BleEndpoint(deviceId: ''))).whenComplete(end);
      return Stream.fromFuture(selected).map((result) {
        result.require();
        final endpoint = result.endpoint as BleEndpoint;
        return ALLBlueDevice(id: endpoint.deviceId, name: null, transport: transport,
            detail: const BleDetail(rssi: 0, connectable: true));
      }).where((device) => filter == null || filter(device));
    }
    return discover(transport: transport, filter: filter, queueCapacity: queueCapacity);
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
    if (selected.isEmpty) return Stream.error(_unsupported(transport));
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
        Stream<ALLBlueDevice> startMonitor() =>
            driver.discover(transport: t, queueCapacity: queueCapacity);
        final devices = switch (t) {
          Transport.ble when driver is BleWebDriver => driver.discoverUsing(_activity),
          Transport.ble => startMonitor(),
          _ => _activity.monitor(t, startMonitor),
        };
        final stream = filter == null ? devices : devices.where(filter);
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
