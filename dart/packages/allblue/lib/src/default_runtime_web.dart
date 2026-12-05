import 'dart:js_interop';
import 'dart:typed_data';

import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart' as core show ALLBlue;
import 'package:allblue_core/allblue_core.dart' hide ALLBlue;
import 'package:allblue_core/allblue_web.dart';
import 'package:allblue_serial/allblue_serial.dart';
import 'package:allblue_usb/allblue_usb.dart';

import 'web_composite_runtime.dart';

@JS('fetch')
external JSPromise<_Response> _fetch(String url);

extension type _Response(JSObject _) implements JSObject {
  external bool get ok;
  external int get status;
  external JSPromise<JSArrayBuffer> arrayBuffer();
}

@JS('navigator')
external _Navigator get _navigator;

extension type _Navigator(JSObject _) implements JSObject {
  external JSObject? get bluetooth;
  external JSObject? get usb;
  external JSObject? get serial;
}

const _asset = 'assets/packages/allblue/wasm/allblue_wasm.wasm';

abstract final class ALLBlueWeb {
  static ALLBlueRuntime _default = _create();

  /// Uses supplied module bytes or lazily fetches [wasmSource] on first use.
  static void configure({
    Uint8List? wasmModule,
    String wasmSource = _asset,
    BleWebHostAdapter? bleHost,
    UsbWebHostAdapter? usbHost,
    SerialWebHostAdapter? serialHost,
  }) {
    _default = _create(
        wasmModule: wasmModule,
        wasmSource: wasmSource,
        bleHost: bleHost,
        usbHost: usbHost,
        serialHost: serialHost);
    ALLBlue._install();
  }

  static ALLBlueRuntime _create({
    Uint8List? wasmModule,
    String wasmSource = _asset,
    BleWebHostAdapter? bleHost,
    UsbWebHostAdapter? usbHost,
    SerialWebHostAdapter? serialHost,
  }) {
    Future<Uint8List>? pending;
    Future<Uint8List> fetch() async {
      try {
        var response = await _fetch(wasmSource).toDart;
        if (response.status == 404 && wasmSource == _asset) {
          // Standalone Dart web builds serve package assets below packages/.
          response =
              await _fetch('packages/allblue/wasm/allblue_wasm.wasm').toDart;
        }
        if (!response.ok) {
          throw ALLBlueIoException(
              'WASM request failed (HTTP ${response.status})');
        }
        return (await response.arrayBuffer().toDart).toDart.asUint8List();
      } catch (_) {
        pending = null;
        rethrow;
      }
    }

    Future<Uint8List> bytes() =>
        wasmModule != null ? Future.value(wasmModule) : pending ??= fetch();
    const browser = BrowserAccess(optionalBleServices: [
      BleGattProfileUuids.ivtService, BleGattProfileUuids.fscService, BleGattProfileUuids.nusService
    ]);
    Future<AccessResult> access(AccessRequest request, bool interactive) async {
      final host = switch (request.transport) {
        Transport.ble => bleHost,
        Transport.usb => usbHost,
        Transport.serial => serialHost,
        _ => null,
      };
      if (host is ALLBlueAccessRuntime) {
        return interactive ? host.requestAccess(request) : host.accessStatus(request);
      }
      if (host == null) {
        return interactive ? browser.requestAccess(request) : browser.accessStatus(request);
      }
      if (request.operation == AccessOperation.pair || request.operation == AccessOperation.select) {
        return const AccessResult(AccessStatus.unsupported);
      }
      final devices = await switch (host) {
        BleWebHostAdapter() => host.getDevices(),
        UsbWebHostAdapter() => host.getDevices(),
        SerialWebHostAdapter() => host.getPorts(),
        _ => throw const ALLBlueUnsupportedException('Unknown browser host'),
      };
      if (request.operation == AccessOperation.discover) return const AccessResult.ready();
      final ep = request.endpoint!;
      final matched = devices.where((d) => switch (ep) {
        BleEndpoint() => d.transport == Transport.ble && d.id == ep.deviceId,
        SerialEndpoint() => d.transport == Transport.serial && d.detail is SerialDetail && (d.detail as SerialDetail).path == ep.path,
        UsbEndpoint() => d.detail is UsbDetail && ep.vid == (d.detail as UsbDetail).vid &&
          ep.pid == (d.detail as UsbDetail).pid && (ep.deviceId == null || d.id == ep.deviceId) &&
          (ep.serialNumber == null || ep.serialNumber == (d.detail as UsbDetail).serialNumber),
        _ => false,
      });
      if (matched.isEmpty) return const AccessResult(AccessStatus.unavailable);
      if (matched.length > 1) return const AccessResult(AccessStatus.selectionNeeded);
      return AccessResult.ready(ep);
    }
    return CompositeWebRuntime(
      access: access,
      capabilities: () => {
        if (bleHost != null || _navigator.bluetooth != null) Transport.ble,
        if (usbHost != null || _navigator.usb != null) Transport.usb,
        if (serialHost != null || _navigator.serial != null) Transport.serial,
      },
      ble: () async {
        if (bleHost == null && _navigator.bluetooth == null) {
          throw const ALLBlueUnsupportedException(
              'Web Bluetooth is unavailable');
        }
        final wasm = await loadBleWasmAbi(await bytes());
        return bleHost == null
            ? createBrowserBleWebDriver(wasm)
            : BleWebDriver(wasm: wasm, host: bleHost);
      },
      usb: () async {
        if (usbHost == null && _navigator.usb == null) {
          throw const ALLBlueUnsupportedException('WebUSB is unavailable');
        }
        final wasm = await loadUsbWasmAbi(await bytes());
        return usbHost == null
            ? createBrowserUsbWebDriver(wasm)
            : UsbWebDriver(wasm: wasm, host: usbHost);
      },
      serial: () async {
        if (serialHost == null && _navigator.serial == null) {
          throw const ALLBlueUnsupportedException('Web Serial is unavailable');
        }
        final wasm = await loadSerialWasmAbi(await bytes());
        return serialHost == null
            ? createBrowserSerialWebDriver(wasm)
            : SerialWebDriver(wasm: wasm, host: serialHost);
      },
    );
  }
}

abstract final class ALLBlue {
  static ALLBlueRuntime? _override;
  static bool _installed = false;

  static void _install() {
    core.ALLBlue.registerRuntime(_override ?? ALLBlueWeb._default);
    _installed = true;
  }

  static void registerRuntime(ALLBlueRuntime? runtime) {
    _override = runtime;
    _install();
  }

  static Set<Transport> get supportedTransports {
    if (!_installed) _install();
    return core.ALLBlue.supportedTransports;
  }

  static bool supportsTransport(Transport transport) {
    if (!_installed) _install();
    return core.ALLBlue.supportsTransport(transport);
  }

  static Future<AccessResult> requestAccess(AccessRequest request) {
    if (!_installed) _install();
    return core.ALLBlue.requestAccess(request);
  }

  static Future<AccessResult> accessStatus(AccessRequest request) {
    if (!_installed) _install();
    return core.ALLBlue.accessStatus(request);
  }

  static Future<ALLBlueChannel> open(ALLBlueEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  }) {
    if (!_installed) _install();
    return core.ALLBlue.open(endpoint, interactive: interactive, retry: retry, cancelToken: cancelToken);
  }

  static Future<List<ALLBlueDevice>> devices(
      {Transport transport = Transport.all, DeviceFilter? filter}) {
    if (!_installed) _install();
    return core.ALLBlue.devices(transport: transport, filter: filter);
  }

  static Future<bool> isDiscovering(Transport transport) {
    if (!_installed) _install();
    return core.ALLBlue.isDiscovering(transport);
  }

  static Stream<bool> watchDiscoveryState({Transport transport = Transport.all}) {
    if (!_installed) _install();
    return core.ALLBlue.watchDiscoveryState(transport: transport);
  }

  static Stream<ALLBlueDevice> discover(
      {Transport transport = Transport.all,
      DeviceFilter? filter,
      NetDiscoveryOptions? net,
      bool interactive = false, int queueCapacity = 256}) {
    if (!_installed) _install();
    return core.ALLBlue.discover(
        transport: transport, filter: filter, queueCapacity: queueCapacity, net: net, interactive: interactive);
  }
}
