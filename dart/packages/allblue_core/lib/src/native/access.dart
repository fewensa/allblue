import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../access.dart';
import '../endpoint.dart';
import '../exception.dart';
import '../transport.dart';
import 'bindings.dart';
import 'custom_flow_bridge.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'open_control.dart';
import 'pairing_dialog.dart';
import 'transport_openers.dart';

final class _AccessRequest extends Struct {
  @Uint32()
  external int structSize;
  @Int32()
  external int operation;
  @Int32()
  external int transport;
  external Pointer<NativeEndpointDescriptor> endpoint;
  external Pointer<Void> control;
  external Pointer<Void> challenge;
  external Pointer<Void> userData;
}

final class _AccessResult extends Opaque {}

typedef _Outcome = ({
  AccessStatus status,
  String? identity,
  String? protocol,
  String? message
});

Future<AccessResult> nativeAccess(
  AccessRequest request, {
  required bool interactive,
}) async {
  final endpoint = request.endpoint;
  Future<_Outcome> run(int pairingDialog) async {
    final call = _AccessCall(
        request.operation, request.transport, interactive, pairingDialog);
    return switch (endpoint) {
      null => await Isolate.run(call.targetless),
      CustomEndpoint() => (
          status: request.operation == AccessOperation.open
              ? AccessStatus.ready
              : AccessStatus.unsupported,
          identity: null,
          protocol: null,
          message: null,
        ),
      BleEndpoint() => await _bleAccess(endpoint, call),
      ClassicEndpoint() => await withNativeClassic(endpoint, call.target),
      UsbEndpoint() => await withNativeUsb(endpoint, call.target),
      SerialEndpoint() => await withNativeSerial(endpoint, call.target),
      NetEndpoint() => await withNativeNet(endpoint, call.target),
    };
  }

  final _Outcome outcome;
  try {
    final handler = request.pairingHandler;
    outcome = interactive && handler != null
        ? await withNativePairingDialog(request.pairingTimeout, handler, run)
        : await run(0);
  } on ALLBlueUnsupportedException catch (error) {
    return AccessResult(AccessStatus.unsupported, error.message);
  }
  if (outcome.status != AccessStatus.ready) {
    return AccessResult(outcome.status, outcome.message);
  }
  return AccessResult.ready(_preparedEndpoint(endpoint, outcome));
}

Future<_Outcome> _bleAccess(BleEndpoint endpoint, _AccessCall call) async {
  final config = endpoint.customFlow;
  final flow = config == null ? null : CustomFlowBridge(config);
  try {
    return await withNativeBle(
      endpoint,
      call.target,
      customFlowParseAddress: flow?.nativeFunction.address,
      customFlowToken: flow?.token,
    );
  } finally {
    flow?.close();
  }
}

final class _AccessCall {
  const _AccessCall(
      this.operation, this.transport, this.interactive, this.pairingDialog);
  final AccessOperation operation;
  final Transport transport;
  final bool interactive;
  final int pairingDialog;

  _Outcome targetless() => _evaluate(AllblueNativeLibrary.instance, 0, nullptr);

  _Outcome target(
    AllblueNativeLibrary lib,
    int kind,
    Pointer<Void> options,
    int Function(Pointer<Pointer<AllblueChannel>>) _,
  ) =>
      _evaluate(lib, kind, options);

  _Outcome _evaluate(
    AllblueNativeLibrary lib,
    int kind,
    Pointer<Void> options,
  ) {
    final dll = lib.library;
    final symbol =
        interactive ? 'allblue_request_access' : 'allblue_access_status';
    if (!dll.providesSymbol(symbol)) {
      return (
        status: AccessStatus.unsupported,
        identity: null,
        protocol: null,
        message: null
      );
    }

    final status = dll.lookupFunction<Int32 Function(Pointer<_AccessResult>),
        int Function(Pointer<_AccessResult>)>('allblue_access_result_status');
    final prepared = dll.lookupFunction<
        Pointer<NativeEndpointDescriptor> Function(Pointer<_AccessResult>),
        Pointer<NativeEndpointDescriptor> Function(
            Pointer<_AccessResult>)>('allblue_access_result_endpoint');
    final free = dll.lookupFunction<Void Function(Pointer<_AccessResult>),
        void Function(Pointer<_AccessResult>)>('allblue_access_result_free');

    return using((arena) {
      final args = arena<_AccessRequest>();
      args.ref
        ..structSize = sizeOf<_AccessRequest>()
        ..operation = operation.index + 1
        ..transport = transport.code;
      if (kind != 0) {
        final target = arena<NativeEndpointDescriptor>();
        target.ref
          ..structSize = sizeOf<NativeEndpointDescriptor>()
          ..kind = kind
          ..options = options;
        args.ref.endpoint = target;
      }
      final out = arena<Pointer<_AccessResult>>();
      lib.checkStatus(_invoke(dll, symbol, args, out));
      final result = out.value;
      if (result == nullptr) {
        throw const ALLBlueInternalException('Missing native access result');
      }
      try {
        final code = status(result);
        final state = code >= 0 && code < AccessStatus.values.length
            ? AccessStatus.values[code]
            : AccessStatus.unknown;
        const messageSymbol = 'allblue_access_result_message';
        final message = dll.providesSymbol(messageSymbol)
            ? _text(dll.lookupFunction<
                Pointer<Utf8> Function(Pointer<_AccessResult>),
                Pointer<Utf8> Function(
                    Pointer<_AccessResult>)>(messageSymbol)(result))
            : null;
        if (state != AccessStatus.ready || kind == 0) {
          return (
            status: state,
            identity: null,
            protocol: null,
            message: message
          );
        }
        final endpoint = prepared(result);
        if (endpoint == nullptr ||
            endpoint.ref.kind != kind ||
            endpoint.ref.options == nullptr) {
          throw const ALLBlueInternalException(
            'Invalid native access endpoint',
          );
        }
        final resolved = endpoint.ref.options;
        final identity = switch (kind) {
          1 => _text(resolved.cast<AllblueBleOpenOpts>().ref.deviceId),
          2 => _text(resolved.cast<AllblueClassicOpenOpts>().ref.deviceId),
          3 => _text(resolved.cast<AllblueUsbOpenOpts>().ref.deviceId),
          4 => _text(resolved.cast<AllblueSerialOpenOpts>().ref.path),
          _ => null,
        };
        final protocol = kind == 2
            ? _text(resolved.cast<AllblueClassicOpenOpts>().ref.mfiProtocol)
            : null;
        return (
          status: state,
          identity: identity,
          protocol: protocol,
          message: message
        );
      } finally {
        free(result);
      }
    });
  }

  int _invoke(DynamicLibrary dll, String symbol, Pointer<_AccessRequest> args,
      Pointer<Pointer<_AccessResult>> out) {
    if (pairingDialog != 0) {
      final pair = dll.lookupFunction<
          Int32 Function(Pointer<_AccessRequest>, Pointer<Void>,
              Pointer<Pointer<_AccessResult>>),
          int Function(Pointer<_AccessRequest>, Pointer<Void>,
              Pointer<Pointer<_AccessResult>>)>(
        'allblue_request_access_with_pairing_dialog',
      );
      return pair(args, Pointer<Void>.fromAddress(pairingDialog), out);
    }
    final evaluate = dll.lookupFunction<
        Int32 Function(
            Pointer<_AccessRequest>, Pointer<Pointer<_AccessResult>>),
        int Function(
            Pointer<_AccessRequest>, Pointer<Pointer<_AccessResult>>)>(symbol);
    return evaluate(args, out);
  }
}

String? _text(Pointer<Utf8> value) =>
    value == nullptr ? null : value.toDartString();

ALLBlueEndpoint? _preparedEndpoint(ALLBlueEndpoint? target, _Outcome outcome) {
  return switch (target) {
    BleEndpoint() when target.deviceId != outcome.identity => BleEndpoint(
        deviceId: outcome.identity!,
        profile: target.profile,
        preferredMtu: target.preferredMtu,
        writeStallTimeout: target.writeStallTimeout,
        ivtFallbackOnCreditTimeout: target.ivtFallbackOnCreditTimeout,
        profileCandidates: target.profileCandidates,
        interChunkDelay: target.interChunkDelay,
        serviceSelectionOrder: target.serviceSelectionOrder,
        serviceUuid: target.serviceUuid,
        writeUuid: target.writeUuid,
        notifyUuid: target.notifyUuid,
        flowUuid: target.flowUuid,
        writeWithResponse: target.writeWithResponse,
        writeMode: target.writeMode,
        overrideChunkSize: target.overrideChunkSize,
        customFlow: target.customFlow,
        connectTimeout: target.connectTimeout,
        ringCapacity: target.ringCapacity,
      ),
    ClassicEndpoint()
        when target.deviceId != outcome.identity ||
            target.mfiProtocol != outcome.protocol =>
      ClassicEndpoint(
        deviceId: outcome.identity!,
        sppUuid: target.sppUuid,
        rfcommChannel: target.rfcommChannel,
        mfiProtocol: outcome.protocol,
        secure: target.secure,
        overflowPolicy: target.overflowPolicy,
        connectTimeout: target.connectTimeout,
        ringCapacity: target.ringCapacity,
      ),
    UsbEndpoint() when target.deviceId != outcome.identity => UsbEndpoint(
        vid: target.vid,
        pid: target.pid,
        serialNumber: target.serialNumber,
        deviceId: outcome.identity,
        configurationValue: target.configurationValue,
        alternateSetting: target.alternateSetting,
        detachKernelDriver: target.detachKernelDriver,
        interfaceNumber: target.interfaceNumber,
        inEndpoint: target.inEndpoint,
        outEndpoint: target.outEndpoint,
        backend: target.backend,
        zeroLengthInPolicy: target.zeroLengthInPolicy,
        androidFd: target.androidFd,
        openTimeout: target.openTimeout,
        ringCapacity: target.ringCapacity,
      ),
    SerialEndpoint() when target.path != outcome.identity => SerialEndpoint(
        path: outcome.identity!,
        baudRate: target.baudRate,
        dataBits: target.dataBits,
        parity: target.parity,
        stopBits: target.stopBits,
        flowControl: target.flowControl,
        androidFd: target.androidFd,
        vid: target.vid,
        pid: target.pid,
        ringCapacity: target.ringCapacity,
      ),
    _ => target,
  };
}
