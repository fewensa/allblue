import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import '../hid_exception.dart';
import '../hid_info.dart';
import '../hid_open_retry.dart';
import '../hid_runtime.dart';
import 'web_hid_driver.dart';

String? _productName(String? value) {
  final name = value?.split('\x00').first;
  return name == null || name.isEmpty ? null : name;
}

extension type _FeaturePromise<T extends JSAny?>(JSPromise<T> _) {
  @JS('catch')
  external JSPromise<JSAny?> onRejected(JSFunction handler);
}

@JS('DOMException')
extension type _DomException(JSObject _) implements JSObject {
  external String get name;
  external String get message;
}

/// Maps the browser's unsupported report error at the JS promise boundary.
Future<T> webHidFeatureResult<T extends JSAny?>(JSPromise<T> promise) async {
  ALLBlueHidException? failure;
  final value = await _FeaturePromise(promise).onRejected(((JSAny? reason) {
    if (reason.instanceOfString('DOMException')) {
      final error = _DomException(reason as JSObject);
      if (error.name == 'NotSupportedError') {
        failure = ALLBlueHidUnsupportedException(error.message);
        return null;
      }
      if (error.name == 'AbortError') {
        failure = ALLBlueHidCancelledException(error.message);
        return null;
      }
    }
    return promise;
  }).toJS).toDart;
  if (failure != null) throw failure!;
  return value as T;
}

/// Creates the Flutter Web (`navigator.hid`) HID runtime.
ALLBlueHidRuntime createHidRuntime() => _defaultRuntime;
final _browserHost = _BrowserWebHidHost();
final _defaultRuntime = WebALLBlueHidRuntime(_browserHost, checkDiscovery: _browserHost._requireHid);

@JS('navigator')
external _JsNavigator? get _navigator;

extension type _JsNavigator._(JSObject _) implements JSObject {
  external _JsHid? get hid;
}

extension type _JsHid._(JSObject _) implements JSObject {
  external JSPromise<JSArray<_JsHidDevice>> getDevices();
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}

extension type _JsHidConnectionEvent._(JSObject _) implements JSObject {
  external _JsHidDevice get device;
}

extension type _JsHidCollectionInfo._(JSObject _) implements JSObject {
  external int? get usagePage;
  external int? get usage;
}

extension type _JsHidInputReportEvent._(JSObject _) implements JSObject {
  external int get reportId;
  external JSDataView get data;
}

extension type _JsHidDevice._(JSObject _) implements JSObject {
  external bool get opened;
  external int get vendorId;
  external int get productId;
  external String? get productName;
  external JSArray<_JsHidCollectionInfo> get collections;
  external JSPromise<JSAny?> open();
  external JSPromise<JSAny?> close();
  external JSPromise<JSAny?> sendReport(int reportId, JSUint8Array data);
  external JSPromise<JSAny?> sendFeatureReport(int reportId, JSUint8Array data);
  external JSPromise<JSDataView> receiveFeatureReport(int reportId);
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
}

Uint8List _dataViewToBytes(JSDataView view) {
  final dartView = view.toDart;
  return Uint8List.fromList(
    dartView.buffer.asUint8List(dartView.offsetInBytes, dartView.lengthInBytes),
  );
}

String _webHidDeviceId(_JsHidDevice device, int index) {
  final collections = device.collections.toDart;
  final usagePage =
      collections.isNotEmpty ? (collections.first.usagePage ?? 0) : 0;
  final usage = collections.isNotEmpty ? (collections.first.usage ?? 0) : 0;
  return 'webhid:${device.vendorId.toRadixString(16)}:'
      '${device.productId.toRadixString(16)}:'
      '${usagePage.toRadixString(16)}:${usage.toRadixString(16)}:$index';
}

ALLBlueHidInfo _toHidInfo(_JsHidDevice device, String id) {
  final collections = device.collections.toDart;
  final usagePage =
      collections.isNotEmpty ? (collections.first.usagePage ?? 0) : 0;
  final usage = collections.isNotEmpty ? (collections.first.usage ?? 0) : 0;
  return ALLBlueHidInfo(
    id: id,
    path: id,
    vid: device.vendorId,
    pid: device.productId,
    usagePage: usagePage,
    usage: usage,
    busType: HidBusType.usb,
    product: _productName(device.productName),
  );
}

final class _BrowserWebHidHost implements WebHidHostAdapter {
  final Map<String, _JsHidDevice> _known = <String, _JsHidDevice>{};

  _JsHid _requireHid() {
    final hid = _navigator?.hid;
    if (hid == null) {
      throw const ALLBlueHidUnsupportedException(
        'WebHID (navigator.hid) is unavailable in this browser context.',
      );
    }
    return hid;
  }

  @override
  Future<List<ALLBlueHidInfo>> getDevices() async {
    final hid = _requireHid();
    final jsList = (await webHidFeatureResult(hid.getDevices())).toDart;
    _known.clear();
    final infos = <ALLBlueHidInfo>[];
    for (var i = 0; i < jsList.length; i++) {
      final dev = jsList[i];
      final id = _webHidDeviceId(dev, i);
      _known[id] = dev;
      infos.add(_toHidInfo(dev, id));
    }
    return infos;
  }

  @override
  Stream<ALLBlueHidInfo> watchConnections() {
    final hid = _requireHid();
    final controller = StreamController<ALLBlueHidInfo>();
    JSFunction? jsListener;

    controller.onListen = () {
      void onConnect(_JsHidConnectionEvent event) {
        final dev = event.device;
        final id = _webHidDeviceId(dev, _known.length);
        _known[id] = dev;
        if (!controller.isClosed) {
          controller.add(_toHidInfo(dev, id));
        }
      }

      jsListener = onConnect.toJS;
      hid.addEventListener('connect', jsListener!);
    };
    controller.onCancel = () {
      final listener = jsListener;
      jsListener = null;
      if (listener != null) {
        hid.removeEventListener('connect', listener);
      }
      unawaited(controller.close());
    };
    return controller.stream;
  }

  @override
  Future<WebHidDeviceAdapter> openAdapter(String deviceIdOrPath) async {
    var dev = _known[deviceIdOrPath];
    if (dev == null) {
      await getDevices();
      dev = _known[deviceIdOrPath];
    }
    if (dev == null) {
      throw ALLBlueHidNotFoundException(
        'WebHID device not found: $deviceIdOrPath',
      );
    }
    return _BrowserWebHidDeviceAdapter(dev);
  }
}

@JS('WeakSet')
extension type _Opening._(JSObject _) implements JSObject {
  external factory _Opening();
  external bool has(JSObject target);
  external void add(JSObject target);
  external bool delete(JSObject target);
}

final _opening = _Opening();

Future<void> _acquire(_JsHidDevice device) async {
  Future<void> attempt() async {
    Object? failure;
    final promise = device.open();
    await _FeaturePromise(promise).onRejected(((JSAny? reason) {
      if (reason.instanceOfString('DOMException') || reason.instanceOfString('Error')) {
        final e = _DomException(reason as JSObject);
        failure = switch (e.name) {
          'BusyError' => TransientHidOpenFailure(ALLBlueHidBusyException(e.message)),
          'TimeoutError' => TransientHidOpenFailure(ALLBlueHidTimeoutException(e.message)),
          'InvalidStateError' => ALLBlueHidBusyException(e.message),
          'NetworkError' => ALLBlueHidDisconnectedException(e.message),
          'NotFoundError' => ALLBlueHidNotFoundException(e.message),
          'AbortError' => ALLBlueHidCancelledException(e.message),
          'SecurityError' || 'NotAllowedError' => ALLBlueHidPermissionException(e.message),
          'NotSupportedError' => ALLBlueHidUnsupportedException(e.message),
          'RangeError' || 'TypeError' || 'SyntaxError' => ALLBlueHidInvalidArgException(e.message),
          'DataError' => ALLBlueHidPacketTooBigException(e.message),
          _ => ALLBlueHidIoException(e.message),
        };
      } else {
        failure = const ALLBlueHidIoException('WebHID acquisition failed');
      }
      return null;
    }).toJS).toDart;
    final error = failure;
    if (error != null) throw error;
  }

  final scope = HidHostOpenScope.current;
  if (scope != null) return scope.acquire(attempt);
  try {
    await attempt();
  } on TransientHidOpenFailure catch (failure) {
    throw failure.cause;
  }
}

final class _BrowserWebHidDeviceAdapter implements WebHidDeviceAdapter, WebHidTrackedOutput {
  _BrowserWebHidDeviceAdapter(this._device);

  final _JsHidDevice _device;
  final StreamController<HidInputReport> _inputController =
      StreamController<HidInputReport>.broadcast();
  JSFunction? _inputListener;

  @override
  Future<void> open() async {
    final scope = HidHostOpenScope.current;
    scope?.check();
    if (_opening.has(_device)) throw const ALLBlueHidBusyException('HID device open is settling');
    _opening.add(_device);
    try {
      if (!_device.opened) {
        await _acquire(_device);
        try {
          scope?.check();
        } on ALLBlueHidException {
          await webHidFeatureResult(_device.close());
          rethrow;
        }
      }
    } finally {
      _opening.delete(_device);
    }
    void onInput(_JsHidInputReportEvent event) {
      if (!_inputController.isClosed) {
        _inputController.add(
          HidInputReport(
            reportId: event.reportId & 0xff,
            data: _dataViewToBytes(event.data),
          ),
        );
      }
    }

    _inputListener = onInput.toJS;
    _device.addEventListener('inputreport', _inputListener!);
  }

  @override
  Future<void> sendReport(int reportId, Uint8List payload) async {
    await sendTrackedReport(reportId,payload,(){});
  }
  @override
  Future<void> sendTrackedReport(int reportId, Uint8List payload, void Function() submitted) async {
    final pending = _device.sendReport(reportId, payload.toJS);
    submitted();
    await webHidFeatureResult(pending);
  }

  @override
  Future<void> sendFeatureReport(int reportId, Uint8List payload) async {
    await webHidFeatureResult(_device.sendFeatureReport(reportId, payload.toJS));
  }

  @override
  Future<Uint8List> receiveFeatureReport(int reportId) async {
    final view = await webHidFeatureResult(_device.receiveFeatureReport(reportId));
    return _dataViewToBytes(view);
  }

  @override
  Stream<HidInputReport> get inputReports => _inputController.stream;

  @override
  Future<void> close() async {
    final listener = _inputListener;
    _inputListener = null;
    if (listener != null) {
      _device.removeEventListener('inputreport', listener);
    }
    if (!_inputController.isClosed) {
      await _inputController.close();
    }
    if (_device.opened) {
      await webHidFeatureResult(_device.close());
    }
  }
}
