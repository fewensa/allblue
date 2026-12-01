import 'dart:typed_data';

import '../wasm/ble_wasm_abi.dart';
import 'ble_web_driver.dart';

/// Non-Web stub for loading `allblue_wasm.wasm` via browser `WebAssembly`.
Future<BleWasmAbi> loadBleWasmAbi(Uint8List wasmBytes) {
  throw UnsupportedError(
    'loadBleWasmAbi requires a Flutter Web runtime (dart:js_interop).',
  );
}

/// Non-Web stub for creating the browser `navigator.bluetooth` driver.
BleWebDriver createBrowserBleWebDriver(BleWasmAbi wasm) {
  throw UnsupportedError(
    'createBrowserBleWebDriver requires a Flutter Web runtime (dart:js_interop).',
  );
}
