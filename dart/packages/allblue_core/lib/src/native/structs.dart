import 'dart:ffi';

import 'package:ffi/ffi.dart';

/// Expected `allblue_abi_version()` return value for ABI v1.
const kAllblueAbiVersion = 1;

// Opaque native handles.
final class AllblueChannel extends Opaque {}

final class AllblueWatcher extends Opaque {}

final class AllblueDiscoverer extends Opaque {}

final class AllblueDiscoverWatcher extends Opaque {}

// Callback native signatures matching c/include/allblue/allblue.h.
typedef AllblueFlowParseNative = Void Function(
  Pointer<Uint8> data,
  Size len,
  Pointer<Int32> outCreditDelta,
  Pointer<Int32> outNewMtu,
  Pointer<Void> userData,
);

typedef AllblueDeviceFilterNative = Uint8 Function(
    Pointer<AllblueDeviceNative> device, Pointer<Void> userData);

typedef AllblueDiscoverNative = Void Function(
    Pointer<AllblueDeviceNative> device, Pointer<Void> userData);

typedef AllblueDoorbellNative = Void Function(Pointer<Void> userData);

typedef AllblueWatchDataNative = Void Function(
    Pointer<Uint8> data, Size len, Pointer<Void> userData);

typedef AllblueWatchStateNative = Void Function(
    Int32 state, Pointer<Void> userData);

typedef AllblueCustomBindSinkNative = Void Function(
    Pointer<Void> ctx, Pointer<AllblueCustomSink> sink);

typedef AllblueCustomMaxPacketNative = Size Function(Pointer<Void> ctx);

typedef AllblueCustomWriteReadyNative = Uint8 Function(Pointer<Void> ctx);

typedef AllblueCustomWritePacketNative = Int32 Function(
  Pointer<Void> ctx,
  Pointer<Uint8> data,
  Size len,
  Pointer<Size> outWritten,
);

typedef AllblueCustomCloseNative = Int32 Function(Pointer<Void> ctx);

typedef AllblueCustomDestroyNative = Void Function(Pointer<Void> ctx);

// Versioned ABI v1 C structs.
final class AllblueCustomSink extends Struct {
  @Uint32()
  external int structSize;
}

final class AllblueCustomFlow extends Struct {
  @Uint32()
  external int structSize;

  @Uint32()
  external int initialCredits;

  @Uint32()
  external int initialMtu;

  external Pointer<NativeFunction<AllblueFlowParseNative>> parseFn;

  external Pointer<Void> userData;
}

final class AllblueCustomDriverVtable extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Void> driverCtx;

  external Pointer<NativeFunction<AllblueCustomBindSinkNative>> onBindSink;

  external Pointer<NativeFunction<AllblueCustomMaxPacketNative>> maxPacketSize;

  external Pointer<NativeFunction<AllblueCustomWriteReadyNative>> isWriteReady;

  external Pointer<NativeFunction<AllblueCustomWritePacketNative>> writePacket;

  external Pointer<NativeFunction<AllblueCustomCloseNative>> close;

  external Pointer<NativeFunction<AllblueCustomDestroyNative>> destroy;
}

final class AllblueDeviceNative extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Utf8> id;

  external Pointer<Utf8> name;

  @Int32()
  external int transport;

  @Int16()
  external int rssi;

  @Uint8()
  external int connectable;

  @Uint8()
  external int paired;

  @Uint16()
  external int vid;

  @Uint16()
  external int pid;

  @Int32()
  external int interfaceNumber;

  external Pointer<Utf8> serialNumber;

  external Pointer<Utf8> path;

  external Pointer<Uint8> manufacturerData;

  @Size()
  external int manufacturerDataLen;

  @Uint16()
  external int manufacturerCompanyId;

  external Pointer<Pointer<Utf8>> serviceUuids;

  @Size()
  external int serviceUuidsLen;
}

final class NativeBleUuidMatch extends Struct {
  @Int32()
  external int kind;
  external Pointer<Utf8> value;
}

final class NativeBleCandidate extends Struct {
  external NativeBleUuidMatch service;
  external NativeBleUuidMatch write;
  external NativeBleUuidMatch notify;
  external NativeBleUuidMatch flow;
}

final class AllblueBleOpenOpts extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Utf8> deviceId;

  @Int32()
  external int profile;

  external Pointer<Utf8> serviceUuid;

  external Pointer<Utf8> writeUuid;

  external Pointer<Utf8> notifyUuid;

  external Pointer<Utf8> flowUuid;

  @Int32()
  external int writeWithResponse;

  @Int32()
  external int writeMode;

  @Size()
  external int overrideChunkSize;

  external Pointer<AllblueCustomFlow> customFlow;

  @Uint32()
  external int connectTimeoutMs;

  @Size()
  external int ringCapacity;
  @Uint16()
  external int preferredMtu;
  @Uint8()
  external int ivtFallback;
  @Uint32()
  external int writeStallTimeout;
  @Size()
  external int serviceSelectionOrder;
  external Pointer<NativeBleCandidate> candidates;
  @Size()
  external int candidateCount;
  @Uint32()
  external int interChunkDelayMs;
}

final class AllblueClassicOpenOpts extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Utf8> deviceId;

  external Pointer<Utf8> sppUuid;

  external Pointer<Utf8> mfiProtocol;

  @Uint8()
  external int secure;

  @Uint32()
  external int connectTimeoutMs;

  @Size()
  external int ringCapacity;
  @Uint8()
  external int rfcommChannel;
  @Size()
  external int overflowPolicy;
}

final class AllblueUsbOpenOpts extends Struct {
  @Uint32()
  external int structSize;

  @Uint16()
  external int vid;

  @Uint16()
  external int pid;

  external Pointer<Utf8> serialNumber;

  @Int32()
  external int interfaceNumber;

  @Int32()
  external int inEndpoint;

  @Int32()
  external int outEndpoint;

  @Int32()
  external int backend;

  @Int32()
  external int androidFd;

  @Uint32()
  external int openTimeoutMs;

  @Size()
  external int ringCapacity;

  external Pointer<Utf8> deviceId;
  @Uint8()
  external int hasConfigurationValue;
  @Uint8()
  external int configurationValue;
  @Uint8()
  external int hasAlternateSetting;
  @Uint8()
  external int alternateSetting;
  @Int8()
  external int detachKernelDriver;
  @Size()
  external int zeroLengthInPolicy;
}

final class AllblueSerialOpenOpts extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Utf8> path;

  @Uint32()
  external int baudRate;

  @Uint8()
  external int dataBits;

  @Uint8()
  external int parity;

  @Uint8()
  external int stopBits;

  @Uint8()
  external int flowControl;

  @Int32()
  external int androidFd;

  @Uint16()
  external int vid;

  @Uint16()
  external int pid;

  @Size()
  external int ringCapacity;
}
