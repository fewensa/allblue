import 'dart:typed_data';

import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_serial/allblue_serial.dart';
import 'package:allblue_usb/allblue_usb.dart';

export 'package:allblue_core/allblue_core.dart' show ALLBlue;

abstract final class ALLBlueWeb {
  static void configure({
    Uint8List? wasmModule,
    String wasmSource = 'assets/packages/allblue/wasm/allblue_wasm.wasm',
    BleWebHostAdapter? bleHost,
    UsbWebHostAdapter? usbHost,
    SerialWebHostAdapter? serialHost,
  }) {
    throw const ALLBlueUnsupportedException(
        'Web configuration requires a browser');
  }
}
