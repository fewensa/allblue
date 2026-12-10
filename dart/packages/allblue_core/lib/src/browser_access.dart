import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'access.dart';
import 'endpoint.dart';
import 'exception.dart';
import 'transport.dart';

@JS('navigator')
external JSObject get _navigator;
@JS('isSecureContext')
external bool get _secure;

@JS('WeakMap')
extension type _DeviceIds._(JSObject _) implements JSObject {
  external factory _DeviceIds();
  external JSString? get(JSObject key);
  external void set(JSObject key, JSString value);
}

final _ids = _DeviceIds();
final _page = DateTime.now().microsecondsSinceEpoch.toRadixString(36);
var _count = 0;
final _handles = Expando<JSObject>();

String _sessionId(JSObject handle, String prefix) {
  final prior = _ids.get(handle);
  if (prior != null) return prior.toDart;
  final id = '$prefix:$_page:${_count++}';
  _ids.set(handle, id.toJS);
  return id;
}

extension type _Device(JSObject _) implements JSObject {
  external String get id;
  external int get vendorId;
  external int get productId;
  external String? get serialNumber;
  external _PortInfo getInfo();
}

extension type _PortInfo(JSObject _) implements JSObject {
  external int? get usbVendorId;
  external int? get usbProductId;
}

/// Read descriptive text from a browser device up to its first NUL byte.
String? browserDeviceText(String? value) {
  if (value == null || value.isEmpty) return null;
  final end = value.indexOf('\x00');
  return end < 0 ? value : (end == 0 ? null : value.substring(0, end));
}

/// IDs without a usable platform serial number are scoped to this page and JS object.
String browserUsbId(JSObject handle) {
  final device = _Device(handle);
  final prefix =
      'webusb:${device.vendorId.toRadixString(16)}:${device.productId.toRadixString(16)}';
  final serial = device.serialNumber;
  return serial == null || serial.isEmpty || serial.contains('\x00')
      ? _sessionId(handle, prefix)
      : '$prefix:$serial';
}

String browserSerialId(JSObject port) => _sessionId(port, 'webserial');

extension type _Promise<T extends JSAny?>(JSPromise<T> _) {
  @JS('catch')
  external JSPromise<JSAny?> onRejected(JSFunction handler);
}

extension type _BrowserError(JSObject _) implements JSObject {
  external String? get name;
  external String? get message;
}

Future<T> _accessPromise<T extends JSAny?>(JSPromise<T> promise,
    {bool chooser = false}) async {
  ALLBlueException? failure;
  final value = await _Promise(promise)
      .onRejected(((JSAny? reason) {
        final err = reason != null && reason.typeofEquals('object')
            ? _BrowserError(reason as JSObject)
            : null;
        final text = err?.message ?? 'Browser access failed';
        failure = switch (err?.name) {
          'AbortError' => ALLBlueCancelledException(text),
          'NotFoundError' when chooser => ALLBlueCancelledException(text),
          'NotFoundError' || 'NetworkError' => ALLBlueNotFoundException(text),
          'SecurityError' ||
          'NotAllowedError' =>
            ALLBluePermissionException(text),
          'TimeoutError' => ALLBlueTimeoutException(text),
          'NotSupportedError' => ALLBlueUnsupportedException(text),
          _ => ALLBlueIoException(text),
        };
        return null;
      }).toJS)
      .toDart;
  if (failure != null) throw failure!;
  return value as T;
}

String? _apiKey(Transport transport) => switch (transport) {
      Transport.ble => 'bluetooth',
      Transport.usb => 'usb',
      Transport.serial => 'serial',
      _ => null
    };

String _list(Transport t) => t == Transport.serial ? 'getPorts' : 'getDevices';
String _chooser(Transport t) =>
    t == Transport.serial ? 'requestPort' : 'requestDevice';

bool _template(ALLBlueEndpoint ep) => switch (ep) {
      BleEndpoint() => ep.deviceId.isEmpty,
      SerialEndpoint() => ep.path.isEmpty,
      UsbEndpoint() => ep.deviceId == null && ep.serialNumber == null,
      _ => false
    };

bool _matches(ALLBlueEndpoint ep, _Device d) => switch (ep) {
      BleEndpoint() => ep.deviceId.isEmpty || ep.deviceId == d.id,
      UsbEndpoint() => ep.vid == d.vendorId &&
          ep.pid == d.productId &&
          (ep.deviceId == null || ep.deviceId == browserUsbId(d)) &&
          (ep.serialNumber == null ||
              ep.serialNumber == d.serialNumber ||
              (ep.deviceId != null &&
                  ep.serialNumber == browserDeviceText(d.serialNumber))),
      SerialEndpoint() => (ep.path.isEmpty || ep.path == browserSerialId(d)) &&
          (ep.vid == null || ep.vid == d.getInfo().usbVendorId) &&
          (ep.pid == null || ep.pid == d.getInfo().usbProductId),
      _ => false,
    };

ALLBlueEndpoint _bind(ALLBlueEndpoint ep, _Device d) {
  final resolved = switch (ep) {
    BleEndpoint() => BleEndpoint(
        deviceId: d.id,
        profile: ep.profile,
        preferredMtu: ep.preferredMtu,
        writeStallTimeout: ep.writeStallTimeout,
        interChunkDelay: ep.interChunkDelay,
        ivtFallbackOnCreditTimeout: ep.ivtFallbackOnCreditTimeout,
        profileCandidates: ep.profileCandidates,
        serviceSelectionOrder: ep.serviceSelectionOrder,
        serviceUuid: ep.serviceUuid,
        writeUuid: ep.writeUuid,
        notifyUuid: ep.notifyUuid,
        flowUuid: ep.flowUuid,
        writeWithResponse: ep.writeWithResponse,
        writeMode: ep.writeMode,
        overrideChunkSize: ep.overrideChunkSize,
        customFlow: ep.customFlow,
        connectTimeout: ep.connectTimeout,
        ringCapacity: ep.ringCapacity),
    UsbEndpoint() => UsbEndpoint(
        vid: ep.vid,
        pid: ep.pid,
        deviceId: browserUsbId(d),
        serialNumber: ep.serialNumber ?? browserDeviceText(d.serialNumber),
        configurationValue: ep.configurationValue,
        alternateSetting: ep.alternateSetting,
        detachKernelDriver: ep.detachKernelDriver,
        interfaceNumber: ep.interfaceNumber,
        inEndpoint: ep.inEndpoint,
        outEndpoint: ep.outEndpoint,
        backend: ep.backend,
        zeroLengthInPolicy: ep.zeroLengthInPolicy,
        androidFd: ep.androidFd,
        openTimeout: ep.openTimeout,
        ringCapacity: ep.ringCapacity),
    SerialEndpoint() => SerialEndpoint(
        path: browserSerialId(d),
        baudRate: ep.baudRate,
        dataBits: ep.dataBits,
        parity: ep.parity,
        stopBits: ep.stopBits,
        flowControl: ep.flowControl,
        androidFd: ep.androidFd,
        vid: ep.vid,
        pid: ep.pid,
        ringCapacity: ep.ringCapacity),
    _ => throw const ALLBlueUnsupportedException(
        'No browser device handle for transport'),
  };
  _handles[resolved] = d;
  return resolved;
}

Map<String, Object> _options(ALLBlueEndpoint ep, List<String> services) =>
    switch (ep) {
      BleEndpoint() => {
          if (ep.serviceUuid == null)
            'acceptAllDevices': true
          else
            'filters': [
              {
                'services': [ep.serviceUuid]
              }
            ],
          'optionalServices': {
            ...services,
            for (final c in ep.profileCandidates)
              if (c.service.kind == BleUuidMatchKind.exact)
                browserBluetoothUuid(c.service.value),
            if (ep.serviceUuid != null) ep.serviceUuid!
          }.toList(),
        },
      UsbEndpoint() => {
          'filters': [
            {
              'vendorId': ep.vid,
              'productId': ep.pid,
              if (ep.serialNumber != null) 'serialNumber': ep.serialNumber
            }
          ]
        },
      SerialEndpoint() => {
          if (ep.vid != null || ep.pid != null)
            'filters': [
              {
                if (ep.vid != null) 'usbVendorId': ep.vid,
                if (ep.pid != null) 'usbProductId': ep.pid
              }
            ]
        },
      _ => throw const ALLBlueUnsupportedException(
          'No browser chooser for transport'),
    };

/// Browser access is independent of WASM instantiation and channel creation.
final class BrowserAccess implements ALLBlueAccessRuntime {
  const BrowserAccess({this.optionalBleServices = const []});
  final List<String> optionalBleServices;

  @override
  Future<AccessResult> requestAccess(AccessRequest request) =>
      _prepare(request, true);
  @override
  Future<AccessResult> accessStatus(AccessRequest request) =>
      _prepare(request, false);

  Future<AccessResult> _prepare(AccessRequest request, bool interactive) async {
    if (request.operation == AccessOperation.localNetwork) {
      return const AccessResult(AccessStatus.unsupported);
    }
    if (!_secure) {
      return const AccessResult(
          AccessStatus.missingConfiguration, 'Secure context required');
    }
    if (request.operation == AccessOperation.pair) {
      return const AccessResult(AccessStatus.unsupported);
    }
    final transport = request.transport;
    if (transport == Transport.all &&
        request.operation == AccessOperation.discover) {
      for (final t in [Transport.ble, Transport.usb, Transport.serial]) {
        final state = await _prepare(AccessRequest.discover(t), false);
        if (state.status != AccessStatus.unsupported) return state;
      }
    }
    final key = _apiKey(transport);
    final api =
        key == null ? null : _navigator.getProperty<JSObject?>(key.toJS);
    if (api == null) return const AccessResult(AccessStatus.unsupported);
    final list = _list(transport);
    try {
      if (request.operation == AccessOperation.discover) {
        if (api.has(list)) {
          await _accessPromise(
              api.callMethod<JSPromise<JSArray<JSObject>>>(list.toJS));
          return const AccessResult.ready();
        }
        if (transport != Transport.ble && api.has('addEventListener')) {
          return const AccessResult.ready();
        }
        return const AccessResult(AccessStatus.unknown);
      }
      final ep = request.endpoint!;
      final select = request.operation == AccessOperation.select;
      final cached = _handles[ep];
      if (select || (interactive && _template(ep) && cached == null)) {
        final chooser = _chooser(transport);
        if (!api.has(chooser)) {
          return const AccessResult(AccessStatus.unsupported);
        }
        if (!interactive) {
          return const AccessResult(AccessStatus.selectionNeeded);
        }
        final options = _options(ep, optionalBleServices);
        final device = await _accessPromise(
            api.callMethod<JSPromise<_Device>>(chooser.toJS, options.jsify()),
            chooser: true);
        if (!_matches(ep, device)) {
          return const AccessResult(AccessStatus.unavailable);
        }
        return AccessResult.ready(_bind(ep, device));
      }
      if (!api.has(list)) {
        if (cached != null) return AccessResult.ready(ep);
        return const AccessResult(AccessStatus.unknown);
      }
      final granted = (await _accessPromise(
              api.callMethod<JSPromise<JSArray<_Device>>>(list.toJS)))
          .toDart;
      final matches = granted
          .where((d) => (cached == null || d == cached) && _matches(ep, d))
          .toList();
      if (matches.length > 1 || (matches.isEmpty && _template(ep))) {
        return const AccessResult(AccessStatus.selectionNeeded);
      }
      if (matches.isEmpty) return const AccessResult(AccessStatus.unavailable);
      return AccessResult.ready(_bind(ep, matches.single));
    } on ALLBlueException catch (error) {
      return AccessResult(
          switch (error.code) {
            ErrorCode.cancelled => AccessStatus.cancelled,
            ErrorCode.timeout => AccessStatus.timeout,
            ErrorCode.permission => AccessStatus.denied,
            ErrorCode.notFound => AccessStatus.unavailable,
            ErrorCode.unsupported => AccessStatus.unsupported,
            _ => AccessStatus.unknown,
          },
          error.message);
    }
  }
}

/// Resolves the exact granted object again at the actual I/O boundary.
Future<JSObject> browserOpenHandle(ALLBlueEndpoint endpoint) async {
  final access =
      await const BrowserAccess().accessStatus(AccessRequest.open(endpoint));
  access.require();
  return _handles[access.endpoint!]!;
}

String browserBluetoothUuid(String uuid) {
  final id = uuid.toLowerCase();
  if (RegExp(r'^(?:[0-9a-f]{4}|[0-9a-f]{8})$').hasMatch(id)) {
    return '${id.padLeft(8, '0')}-0000-1000-8000-00805f9b34fb';
  }
  if (!RegExp(r'^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$').hasMatch(id)) {
    throw ALLBlueInvalidArgException('Invalid Bluetooth UUID: $uuid');
  }
  return id;
}
