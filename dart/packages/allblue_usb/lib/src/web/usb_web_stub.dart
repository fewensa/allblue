import 'dart:typed_data';

import '../wasm/usb_wasm_abi.dart';
import 'usb_web_driver.dart';

/// Non-Web stub for loading `allblue_wasm.wasm` via browser `WebAssembly`.
Future<UsbWasmAbi> loadUsbWasmAbi(Uint8List wasmBytes) {
  throw UnsupportedError(
    'loadUsbWasmAbi requires a Flutter Web runtime (dart:js_interop).',
  );
}

/// Non-Web stub for creating the browser `navigator.usb` driver.
UsbWebDriver createBrowserUsbWebDriver(UsbWasmAbi wasm) {
  throw UnsupportedError(
    'createBrowserUsbWebDriver requires a Flutter Web runtime (dart:js_interop).',
  );
}
