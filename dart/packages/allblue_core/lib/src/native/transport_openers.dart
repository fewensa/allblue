import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../endpoint.dart';
import '../exception.dart';
import 'bindings.dart';
import 'library_loader.dart';
import 'open_control.dart';
import 'worker_isolate.dart';

/// Opens a native BLE channel on a background Isolate.
Future<int> runOpenBle(
  BleEndpoint endpoint, {
  NativeOpenRequest? request,
  int? customFlowParseAddress,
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

  final result = await Isolate.run<WorkerCallResult<int>>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueBleOpenOpts>();
    final outCh = calloc<Pointer<AllblueChannel>>();
    final allocated = <Pointer<NativeType>>[opts, outCh];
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
          ..userData = nullptr;
      }
      Pointer<NativeBleCandidate> rows = nullptr;
      if (candidates.isNotEmpty || delayMs != 0) {
        if (!lib.library.providesSymbol('allblue_ble_profile_info')) {
          throw const ALLBlueUnsupportedException(
              'Native library lacks BLE profile selection and pacing');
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

      final status = openNativeEndpoint(lib, 1, opts.cast(), request, outCh,
          () => lib.bindings.openBle(opts, outCh));
      if (status != 0) {
        return WorkerCallResult<int>.err(status, lib.lastErrorMessage());
      }
      return WorkerCallResult<int>.ok(outCh.value.address);
    } finally {
      for (final ptr in allocated) {
        calloc.free(ptr);
      }
    }
  });
  return result.unwrap();
}

/// Opens a native Bluetooth Classic channel on a background Isolate.
Future<int> runOpenClassic(ClassicEndpoint endpoint, {NativeOpenRequest? request}) async {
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

  final result = await Isolate.run<WorkerCallResult<int>>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueClassicOpenOpts>();
    final outCh = calloc<Pointer<AllblueChannel>>();
    final allocated = <Pointer<NativeType>>[opts, outCh];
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

      final status = openNativeEndpoint(lib, 2, opts.cast(), request, outCh,
          () => lib.bindings.openClassic(opts, outCh));
      if (status != 0) {
        return WorkerCallResult<int>.err(status, lib.lastErrorMessage());
      }
      return WorkerCallResult<int>.ok(outCh.value.address);
    } finally {
      for (final ptr in allocated) {
        calloc.free(ptr);
      }
    }
  });
  return result.unwrap();
}

/// Opens a native USB channel on a background Isolate.
Future<int> runOpenUsb(UsbEndpoint endpoint, {NativeOpenRequest? request}) async {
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

  final result = await Isolate.run<WorkerCallResult<int>>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueUsbOpenOpts>();
    final outCh = calloc<Pointer<AllblueChannel>>();
    final allocated = <Pointer<NativeType>>[opts, outCh];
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

      final status = openNativeEndpoint(lib, 3, opts.cast(), request, outCh,
          () => lib.bindings.openUsb(opts, outCh));
      if (status != 0) {
        return WorkerCallResult<int>.err(status, lib.lastErrorMessage());
      }
      return WorkerCallResult<int>.ok(outCh.value.address);
    } finally {
      for (final ptr in allocated) {
        calloc.free(ptr);
      }
    }
  });
  return result.unwrap();
}

/// Opens a native Serial / UART channel on a background Isolate.
Future<int> runOpenSerial(SerialEndpoint endpoint, {NativeOpenRequest? request}) async {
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

  final result = await Isolate.run<WorkerCallResult<int>>(() {
    final lib = AllblueNativeLibrary.instance;
    final opts = calloc<AllblueSerialOpenOpts>();
    final outCh = calloc<Pointer<AllblueChannel>>();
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

      final status = openNativeEndpoint(lib, 4, opts.cast(), request, outCh,
          () => lib.bindings.openSerial(opts, outCh));
      if (status != 0) {
        return WorkerCallResult<int>.err(status, lib.lastErrorMessage());
      }
      return WorkerCallResult<int>.ok(outCh.value.address);
    } finally {
      calloc.free(pathPtr);
      calloc.free(opts);
      calloc.free(outCh);
    }
  });
  return result.unwrap();
}
