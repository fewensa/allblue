import 'dart:ffi';

import 'package:ffi/ffi.dart';

import '../hid_info.dart';
import 'hid_structs.dart';

String? _readOptionalString(Pointer<Utf8> ptr) {
  if (ptr == nullptr) {
    return null;
  }
  return ptr.toDartString();
}

/// Marshals a borrowed `allblue_hid_info_t` into an immutable [ALLBlueHidInfo].
ALLBlueHidInfo marshalNativeHidInfo(AllblueHidInfoNative native) {
  return ALLBlueHidInfo(
    id: _readOptionalString(native.id) ?? '',
    path: _readOptionalString(native.path) ?? '',
    vid: native.vid,
    pid: native.pid,
    releaseNumber: native.releaseNumber,
    usagePage: native.usagePage,
    usage: native.usage,
    busType: HidBusType.fromCode(native.busType),
    serialNumber: _readOptionalString(native.serialNumber),
    manufacturer: _readOptionalString(native.manufacturer),
    product: _readOptionalString(native.product),
    maxInputReportLen: native.maxInputReportLen,
    maxOutputReportLen: native.maxOutputReportLen,
    maxFeatureReportLen: native.maxFeatureReportLen,
  );
}
