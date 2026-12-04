import 'dart:async';
import 'dart:collection';
import 'dart:typed_data';

import '../hid_device.dart';
import '../hid_exception.dart';
import '../hid_info.dart';
import '../hid_runtime.dart';
import '../hid_write_report.dart';
import 'web_hid_discovery.dart';

part 'web_hid_output.dart';

/// Low-level per-device adapter backing [WebALLBlueHidDevice].
///
/// On Flutter Web this wraps a browser `HIDDevice` from `navigator.hid`; on VM
/// tests it can be implemented by deterministic in-memory fakes.
abstract interface class WebHidDeviceAdapter {
  Future<void> open();

  Future<void> sendReport(int reportId, Uint8List payload);

  Future<void> sendFeatureReport(int reportId, Uint8List payload);

  /// Returns raw bytes from WebHID `receiveFeatureReport(reportId)`.
  Future<Uint8List> receiveFeatureReport(int reportId);

  /// Stream of browser `inputreport` events (`reportId` separate from `data`).
  Stream<HidInputReport> get inputReports;

  Future<void> close();
}

/// Host adapter representing browser `navigator.hid` enumeration & hotplug.
abstract interface class WebHidHostAdapter {
  Future<List<ALLBlueHidInfo>> getDevices();

  Stream<ALLBlueHidInfo> watchConnections();

  Future<WebHidDeviceAdapter> openAdapter(String deviceIdOrPath);
}

/// WebHID implementation of [ALLBlueHidRuntime].
final class WebALLBlueHidRuntime implements ALLBlueHidRuntime, HidDiscoveryStateRuntime {
  const WebALLBlueHidRuntime(this.host, {this.checkDiscovery});

  final void Function()? checkDiscovery;
  static final _monitors = Expando<WebHidDiscovery>();
  WebHidDiscovery get _monitor => _monitors[host] ??= WebHidDiscovery();

  @override
  Future<bool> isDiscovering() async {
    checkDiscovery?.call();
    return _monitor.active;
  }

  @override
  Stream<bool> watchDiscoveryState() async* {
    checkDiscovery?.call();
    yield* _monitor.watch();
  }

  final WebHidHostAdapter host;

  @override
  Future<List<ALLBlueHidInfo>> devices({HidDeviceFilter? filter}) async {
    final all = await host.getDevices();
    if (filter == null) {
      return List<ALLBlueHidInfo>.unmodifiable(all);
    }
    return List<ALLBlueHidInfo>.unmodifiable(all.where(filter));
  }

  @override
  Stream<ALLBlueHidInfo> discover({
    HidDeviceFilter? filter,
    int queueCapacity = 256,
  }) {
    if (queueCapacity <= 0) {
      return Stream<ALLBlueHidInfo>.error(
        const ALLBlueHidInvalidArgException('queueCapacity must be positive'),
      );
    }
    final devices = _monitor.discover(host.watchConnections);
    return filter == null ? devices : devices.where(filter);
  }

  @override
  Future<ALLBlueHidDevice> open(ALLBlueHidInfo info) {
    final key = info.id.isNotEmpty ? info.id : info.path;
    return openPath(key);
  }

  @override
  Future<ALLBlueHidDevice> openPath(String deviceIdOrPath) async {
    final adapter = await host.openAdapter(deviceIdOrPath);
    await adapter.open();
    return WebALLBlueHidDevice(adapter);
  }
}

final class _PendingRead {
  _PendingRead(this.completer);

  final Completer<void> completer;
}

/// WebHID implementation of [ALLBlueHidDevice] with Broadcast-Tee isolation and
/// identical Report ID `0` (unnumbered) vs `1..255` (numbered) framing.
final class WebALLBlueHidDevice implements HidOutputReportingDevice {
  WebALLBlueHidDevice(
    this._adapter, {
    int readQueueCapacity = 256,
  }) : _readQueueCapacity = readQueueCapacity <= 0 ? 256 : readQueueCapacity {
    _inputSub = _adapter.inputReports.listen(
      _onInputReport,
      onDone: _onDisconnected,
      onError: (_) => _onDisconnected(),
    );
  }

  final WebHidDeviceAdapter _adapter;
  final _output = _WebOutputQueue();
  final int _readQueueCapacity;
  final Queue<HidInputReport> _trackBQueue = Queue<HidInputReport>();
  final List<_PendingRead> _waiters = <_PendingRead>[];
  final Set<_WebHidReportWatcher> _watchers = <_WebHidReportWatcher>{};
  StreamSubscription<HidInputReport>? _inputSub;
  bool _closed = false;
  Future<void>? _closeFuture;

  void _requireOpen() {
    if (_closed) {
      throw const ALLBlueHidDisconnectedException('HID device is closed');
    }
  }

  void _onInputReport(HidInputReport report) {
    if (_closed) {
      return;
    }
    final normalized = HidInputReport(
      reportId: report.reportId & 0xff,
      data: Uint8List.fromList(report.data),
    );
    // Track B bounded queue (DropOldest on overflow).
    if (_trackBQueue.length >= _readQueueCapacity) {
      _trackBQueue.removeFirst();
    }
    _trackBQueue.addLast(normalized);
    // Track A independent Broadcast-Tee watchers.
    for (final watcher in _watchers.toList()) {
      watcher.push(normalized);
    }
    _wakeWaiters();
  }

  void _onDisconnected() {
    _closed = true;
    _output.stop(const ALLBlueHidDisconnectedException('HID device disconnected'));
    _wakeWaiters();
    for (final watcher in _watchers.toList()) {
      unawaited(watcher.close());
    }
    _watchers.clear();
  }

  void _wakeWaiters() {
    if (_waiters.isEmpty) {
      return;
    }
    final active = _waiters.toList();
    _waiters.clear();
    for (final waiter in active) {
      if (!waiter.completer.isCompleted) {
        waiter.completer.complete();
      }
    }
  }

  @override
  Future<int> writeOutputReport(int reportId, Uint8List payload) async =>
      (await writeReport(reportId, payload)).writtenOrThrow();

  @override
  Future<HidWriteReport> writeReport(int reportId, Uint8List payload, {void Function()? onSubmitted}) {
    validateHidReportId(reportId);
    return _output.write(_adapter,reportId,payload,_requireOpen,onSubmitted);
  }

  @override
  Future<void> cancelWrites() async => _output.stop(const ALLBlueHidCancelledException('HID output writes cancelled'));

  @override
  Future<(int reportId, Uint8List data)> readInputReport({
    int maxBytes = 64,
    Duration timeout = const Duration(seconds: 5),
  }) async {
    if (maxBytes < 0) {
      throw const ALLBlueHidInvalidArgException(
          'maxBytes must be non-negative');
    }
    if (timeout.isNegative) {
      throw const ALLBlueHidInvalidArgException('timeout must be non-negative');
    }
    final deadline = DateTime.now().add(timeout);

    while (true) {
      if (_trackBQueue.isNotEmpty) {
        final next = _trackBQueue.first;
        if (next.data.length > maxBytes) {
          // Leave queued for retry, matching allblue_hid_read_input_report.
          throw ALLBlueHidPacketTooBigException(
            'Input report length ${next.data.length} exceeds maxBytes $maxBytes',
          );
        }
        _trackBQueue.removeFirst();
        return (next.reportId, Uint8List.fromList(next.data));
      }
      if (_closed) {
        throw const ALLBlueHidDisconnectedException('HID device is closed');
      }
      final remaining = deadline.difference(DateTime.now());
      if (remaining <= Duration.zero) {
        throw const ALLBlueHidTimeoutException('Timed out reading HID report');
      }
      final pending = _PendingRead(Completer<void>());
      _waiters.add(pending);
      try {
        await pending.completer.future.timeout(remaining);
      } on TimeoutException {
        _waiters.remove(pending);
        if (_trackBQueue.isEmpty) {
          throw const ALLBlueHidTimeoutException(
            'Timed out reading HID report',
          );
        }
      }
    }
  }

  @override
  Future<void> sendFeatureReport(int reportId, Uint8List payload) async {
    validateHidReportId(reportId);
    _requireOpen();
    await _adapter.sendFeatureReport(reportId, Uint8List.fromList(payload));
  }

  @override
  Future<Uint8List> getFeatureReport(int reportId, {int maxLength = 64}) async {
    validateHidReportId(reportId);
    if (maxLength < 0) {
      throw const ALLBlueHidInvalidArgException(
        'maxLength must be non-negative',
      );
    }
    _requireOpen();
    final raw = await _adapter.receiveFeatureReport(reportId);
    return normalizeFeatureReportPayload(
      reportId,
      raw,
      maxLength: maxLength,
    );
  }

  @override
  Stream<HidInputReport> watchInputReports({int queueCapacity = 256}) {
    if (queueCapacity <= 0) {
      return Stream<HidInputReport>.error(
        const ALLBlueHidInvalidArgException('queueCapacity must be positive'),
      );
    }
    if (_closed) {
      return const Stream<HidInputReport>.empty();
    }
    late final _WebHidReportWatcher watcher;
    watcher = _WebHidReportWatcher(
      capacity: queueCapacity,
      onDisposed: _watchers.remove,
    );
    _watchers.add(watcher);
    return watcher.stream;
  }

  @override
  Future<void> clearReadBuffer() async {
    _requireOpen();
    _trackBQueue.clear();
  }

  @override
  Future<void> close() => _closeFuture ??= _performClose();

  Future<void> _performClose() async {
    if (_closed) {
      return;
    }
    _closed = true;
    _output.stop(const ALLBlueHidDisconnectedException('HID device closed'));
    await _inputSub?.cancel();
    _inputSub = null;
    _wakeWaiters();
    for (final watcher in _watchers.toList()) {
      await watcher.close();
    }
    _watchers.clear();
    await _adapter.close();
  }
}

final class _WebHidReportWatcher {
  _WebHidReportWatcher({
    required this.capacity,
    required this.onDisposed,
  }) {
    _controller = StreamController<HidInputReport>(
      onListen: _drain,
      onCancel: close,
    );
  }

  final int capacity;
  final void Function(_WebHidReportWatcher watcher) onDisposed;

  late final StreamController<HidInputReport> _controller;
  final Queue<HidInputReport> _queue = Queue<HidInputReport>();
  bool _closed = false;

  Stream<HidInputReport> get stream => _controller.stream;

  void push(HidInputReport report) {
    if (_closed) {
      return;
    }
    if (_controller.hasListener && !_controller.isPaused) {
      _controller.add(report);
      return;
    }
    if (_queue.length >= capacity) {
      _queue.removeFirst();
    }
    _queue.addLast(report);
  }

  void _drain() {
    while (!_closed && _queue.isNotEmpty && !_controller.isClosed) {
      _controller.add(_queue.removeFirst());
    }
  }

  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    onDisposed(this);
    _queue.clear();
    if (!_controller.isClosed) {
      await _controller.close();
    }
  }
}
