import 'dart:ffi';

import 'package:ffi/ffi.dart';

/// Opaque native handle for `allblue_hid_device_t`.
final class AllblueHidDevice extends Opaque {}

/// Opaque native handle for `allblue_hid_discover_watcher_t`.
final class AllblueHidDiscoverWatcher extends Opaque {}

/// Opaque native handle for `allblue_hid_input_sink_t`.
final class AllblueHidInputSink extends Opaque {}

/// Opaque native handle for `allblue_hid_watcher_t`.
final class AllblueHidWatcher extends Opaque {}

/// Native callback signature for `allblue_hid_doorbell_fn`.
typedef AllblueHidDoorbellNative = Void Function(Pointer<Void> userData);

/// Native callback signature for `allblue_hid_filter_fn`.
typedef AllblueHidFilterNative = Uint8 Function(
  Pointer<AllblueHidInfoNative> info,
  Pointer<Void> userData,
);

/// Native callback signature for `allblue_hid_custom_vtable_t.bind`.
typedef AllblueHidCustomBindNative = Void Function(
  Pointer<Void> userData,
  Pointer<AllblueHidInputSink> sink,
);

/// Native callback signature for `allblue_hid_custom_vtable_t.write_output`.
typedef AllblueHidCustomWriteOutputNative = Int32 Function(
  Pointer<Void> userData,
  Uint8 reportId,
  Pointer<Uint8> payload,
  Size len,
  Pointer<Size> outWritten,
);

/// Native callback signature for `allblue_hid_custom_vtable_t.send_feature`.
typedef AllblueHidCustomSendFeatureNative = Int32 Function(
  Pointer<Void> userData,
  Uint8 reportId,
  Pointer<Uint8> payload,
  Size len,
);

/// Native callback signature for `allblue_hid_custom_vtable_t.get_feature`.
typedef AllblueHidCustomGetFeatureNative = Int32 Function(
  Pointer<Void> userData,
  Uint8 reportId,
  Pointer<Uint8> buf,
  Size cap,
  Pointer<Size> outLen,
);

/// Native callback signature for `allblue_hid_custom_vtable_t.destroy`.
typedef AllblueHidCustomDestroyNative = Void Function(Pointer<Void> userData);

/// Native struct mirroring `allblue_hid_info_t`.
final class AllblueHidInfoNative extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Utf8> id;
  external Pointer<Utf8> path;

  @Uint16()
  external int vid;

  @Uint16()
  external int pid;

  @Uint16()
  external int releaseNumber;

  @Uint16()
  external int usagePage;

  @Uint16()
  external int usage;

  @Int32()
  external int busType;

  external Pointer<Utf8> serialNumber;
  external Pointer<Utf8> manufacturer;
  external Pointer<Utf8> product;

  @Size()
  external int maxInputReportLen;

  @Size()
  external int maxOutputReportLen;

  @Size()
  external int maxFeatureReportLen;
}

/// Native struct mirroring `allblue_hid_custom_vtable_t`.
final class AllblueHidCustomVtableNative extends Struct {
  @Uint32()
  external int structSize;

  external Pointer<Void> userData;
  external Pointer<NativeFunction<AllblueHidCustomBindNative>> bind;
  external Pointer<NativeFunction<AllblueHidCustomWriteOutputNative>>
      writeOutput;
  external Pointer<NativeFunction<AllblueHidCustomSendFeatureNative>>
      sendFeature;
  external Pointer<NativeFunction<AllblueHidCustomGetFeatureNative>> getFeature;
  external Pointer<NativeFunction<AllblueHidCustomDestroyNative>> destroy;
}
