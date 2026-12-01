import 'dart:typed_data';

import '../wasm/serial_wasm_abi.dart';
import 'serial_web_driver.dart';

/// Non-Web stub for loading `allblue_wasm.wasm` via browser `WebAssembly`.
Future<SerialWasmAbi> loadSerialWasmAbi(Uint8List wasmBytes) {
  throw UnsupportedError(
    'loadSerialWasmAbi requires a Flutter Web runtime (dart:js_interop).',
  );
}

/// Non-Web stub for creating the browser `navigator.serial` driver.
SerialWebDriver createBrowserSerialWebDriver(SerialWasmAbi wasm) {
  throw UnsupportedError(
    'createBrowserSerialWebDriver requires a Flutter Web runtime (dart:js_interop).',
  );
}
