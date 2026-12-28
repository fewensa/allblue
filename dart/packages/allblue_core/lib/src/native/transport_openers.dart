import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../endpoint.dart';
import '../exception.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'open_control.dart';

Future<T> withNativeBle<T>(
  BleEndpoint endpoint,
  NativeEndpointCall<T> call, {
  int? customFlowParseAddress,
  int? customFlowToken,
}) async {
  endpoint.validateBleOptions();
  final preferredMtu = endpoint.preferredMtu ?? 0;
  final stallMs = endpoint.writeStallTimeout?.inMilliseconds ?? 0;
  final fallback = endpoint.ivtFallbackOnCreditTimeout;
  final candidates = List<BleProfileCandidate>.of(endpoint.profileCandidates);
  final delayMs = endpoint.interChunkDelay.inMilliseconds;
  final deviceId = endpoint.deviceId;
  final profile = endpoint.profile.code;
  final order = endpoint.serviceSelectionOrder.index;
  final serviceUuid = endpoint.serviceUuid;
  final writeUuid = endpoint.writeUuid;
  final notifyUuid = endpoint.notifyUuid;
  final flowUuid = endpoint.flowUuid;
  final writeWithResponse = switch (endpoint.writeWithResponse) {
    null => -1,
    false => 0,
    true => 1,
  };
  final writeMode = endpoint.writeMode.code;
  final overrideChunkSize = endpoint.overrideChunkSize;
  final initialCredits = endpoint.customFlow?.initialCredits ?? 0;
  final initialMtu = endpoint.customFlow?.initialMtu ?? 0;
  final connectTimeoutMs = endpoint.connectTimeout.inMilliseconds;
  final ringCapacity = endpoint.ringCapacity;

  return Isolate.run<T>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueBleOpenOpts>();
    final allocated = <Pointer<NativeType>>[opts];
    Pointer<Utf8> allocStr(String? s) {
      if (s == null) {
        return nullptr;
      }
      final ptr = s.toNativeUtf8();
      allocated.add(ptr);
      return ptr;
    }

    try {
      Pointer<AllblueCustomFlow> flowPtr = nullptr;
      if (customFlowParseAddress != null) {
        flowPtr = calloc<AllblueCustomFlow>();
        allocated.add(flowPtr);
        flowPtr.ref
          ..structSize = sizeOf<AllblueCustomFlow>()
          ..initialCredits = initialCredits
          ..initialMtu = initialMtu
          ..parseFn =
              Pointer<NativeFunction<AllblueFlowParseNative>>.fromAddress(
            customFlowParseAddress,
          )
          ..userData = Pointer.fromAddress(customFlowToken ?? 0);
      }
      Pointer<NativeBleCandidate> rows = nullptr;
      if (candidates.isNotEmpty || delayMs != 0) {
        if (!lib.library.providesSymbol('allblue_ble_profile_info')) {
          throw const ALLBlueUnsupportedException(
            'Native library lacks BLE profile selection and pacing',
          );
        }
      }
      if (candidates.isNotEmpty) {
        rows = calloc<NativeBleCandidate>(candidates.length);
        allocated.add(rows);
        void selector(NativeBleUuidMatch out, BleUuidMatch? value) {
          if (value == null) return;
          out.kind = value.kind.index;
          out.value = allocStr(value.value);
        }

        for (var i = 0; i < candidates.length; i++) {
          final c = candidates[i];
          selector(rows[i].service, c.service);
          selector(rows[i].write, c.write);
          selector(rows[i].notify, c.notify);
          selector(rows[i].flow, c.flow);
        }
      }
      opts.ref
        ..preferredMtu = preferredMtu
        ..writeStallTimeout = stallMs
        ..ivtFallback = fallback ? 1 : 0
        ..candidates = rows
        ..candidateCount = candidates.length
        ..interChunkDelayMs = delayMs
        ..structSize = sizeOf<AllblueBleOpenOpts>()
        ..deviceId = allocStr(deviceId)
        ..serviceSelectionOrder = order
        ..profile = profile
        ..serviceUuid = allocStr(serviceUuid)
        ..writeUuid = allocStr(writeUuid)
        ..notifyUuid = allocStr(notifyUuid)
        ..flowUuid = allocStr(flowUuid)
        ..writeWithResponse = writeWithResponse
        ..writeMode = writeMode
        ..overrideChunkSize = overrideChunkSize
        ..customFlow = flowPtr
        ..connectTimeoutMs = connectTimeoutMs
        ..ringCapacity = ringCapacity;

      return call(
        lib,
        1,
        opts.cast(),
        (out) => lib.bindings.openBle(opts, out),
      );
    } finally {
      for (final ptr in allocated) {
        calloc.free(ptr);
      }
    }
  });
}

Future<T> withNativeClassic<T>(
  ClassicEndpoint endpoint,
  NativeEndpointCall<T> call,
) async {
  final deviceId = endpoint.deviceId;
  final sppUuid = endpoint.sppUuid;
  final channel = endpoint.rfcommChannel;
  if (channel != null && (channel < 1 || channel > 30)) {
    throw RangeError.range(channel, 1, 30, 'rfcommChannel');
  }
  final mfiProtocol = endpoint.mfiProtocol;
  final overflow = endpoint.overflowPolicy.index;
  final secure = endpoint.secure ? 1 : 0;
  final connectTimeoutMs = endpoint.connectTimeout.inMilliseconds;
  final ringCapacity = endpoint.ringCapacity;

  return Isolate.run<T>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueClassicOpenOpts>();
    final allocated = <Pointer<NativeType>>[opts];
    Pointer<Utf8> allocStr(String? s) {
      if (s == null) {
        return nullptr;
      }
      final ptr = s.toNativeUtf8();
      allocated.add(ptr);
      return ptr;
    }

    try {
      opts.ref
        ..structSize = sizeOf<AllblueClassicOpenOpts>()
        ..deviceId = allocStr(deviceId)
        ..sppUuid = allocStr(sppUuid)
        ..rfcommChannel = channel ?? 0
        ..mfiProtocol = allocStr(mfiProtocol)
        ..overflowPolicy = overflow
        ..secure = secure
        ..connectTimeoutMs = connectTimeoutMs
        ..ringCapacity = ringCapacity;

      return call(
        lib,
        2,
        opts.cast(),
        (out) => lib.bindings.openClassic(opts, out),
      );
    } finally {
      for (final ptr in allocated) {
        calloc.free(ptr);
      }
    }
  });
}

Future<T> withNativeUsb<T>(
  UsbEndpoint endpoint,
  NativeEndpointCall<T> call,
) async {
  final vid = endpoint.vid;
  final pid = endpoint.pid;
  final serialNumber = endpoint.serialNumber;
  final deviceId = endpoint.deviceId;
  final configuration = endpoint.configurationValue;
  final alternate = endpoint.alternateSetting;
  for (final value in [configuration, alternate]) {
    if (value != null) RangeError.checkValueInInterval(value, 0, 255);
  }
  final detach = endpoint.detachKernelDriver;
  final interfaceNumber = endpoint.interfaceNumber ?? -1;
  final inEndpoint = endpoint.inEndpoint ?? -1;
  final outEndpoint = endpoint.outEndpoint ?? -1;
  final backend = endpoint.backend.code;
  final zlp = endpoint.zeroLengthInPolicy.index;
  final androidFd = endpoint.androidFd ?? -1;
  final openTimeoutMs = endpoint.openTimeout.inMilliseconds;
  final ringCapacity = endpoint.ringCapacity;

  return Isolate.run<T>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueUsbOpenOpts>();
    final allocated = <Pointer<NativeType>>[opts];
    Pointer<Utf8> allocStr(String? s) {
      if (s == null) {
        return nullptr;
      }
      final ptr = s.toNativeUtf8();
      allocated.add(ptr);
      return ptr;
    }

    try {
      opts.ref
        ..structSize = sizeOf<AllblueUsbOpenOpts>()
        ..vid = vid
        ..pid = pid
        ..deviceId = allocStr(deviceId)
        ..hasConfigurationValue = configuration == null ? 0 : 1
        ..configurationValue = configuration ?? 0
        ..hasAlternateSetting = alternate == null ? 0 : 1
        ..alternateSetting = alternate ?? 0
        ..detachKernelDriver = detach == null ? 0 : (detach ? 1 : -1)
        ..serialNumber = allocStr(serialNumber)
        ..interfaceNumber = interfaceNumber
        ..inEndpoint = inEndpoint
        ..outEndpoint = outEndpoint
        ..zeroLengthInPolicy = zlp
        ..backend = backend
        ..androidFd = androidFd
        ..openTimeoutMs = openTimeoutMs
        ..ringCapacity = ringCapacity;

      return call(
        lib,
        3,
        opts.cast(),
        (out) => lib.bindings.openUsb(opts, out),
      );
    } finally {
      for (final ptr in allocated) {
        calloc.free(ptr);
      }
    }
  });
}

Future<T> withNativeSerial<T>(
  SerialEndpoint endpoint,
  NativeEndpointCall<T> call,
) async {
  final path = endpoint.path;
  final baudRate = endpoint.baudRate;
  final dataBits = endpoint.dataBits;
  final parity = endpoint.parity.code;
  final stopBits = endpoint.stopBits.code;
  final flowControl = endpoint.flowControl.code;
  final androidFd = endpoint.androidFd ?? -1;
  final vid = endpoint.vid ?? 0;
  final pid = endpoint.pid ?? 0;
  final ringCapacity = endpoint.ringCapacity;

  return Isolate.run<T>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueSerialOpenOpts>();
    final pathPtr = path.toNativeUtf8();
    try {
      opts.ref
        ..structSize = sizeOf<AllblueSerialOpenOpts>()
        ..path = pathPtr
        ..baudRate = baudRate
        ..dataBits = dataBits
        ..parity = parity
        ..stopBits = stopBits
        ..flowControl = flowControl
        ..androidFd = androidFd
        ..vid = vid
        ..pid = pid
        ..ringCapacity = ringCapacity;

      return call(
        lib,
        4,
        opts.cast(),
        (out) => lib.bindings.openSerial(opts, out),
      );
    } finally {
      calloc.free(pathPtr);
      calloc.free(opts);
    }
  });
}
