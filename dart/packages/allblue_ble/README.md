# allblue_ble

Modular Bluetooth Low Energy (GATT) transport plugin for ALLBlue.

## Features

- Re-exports `BleEndpoint`, `BleProfile`, and `BleDetail` alongside the
  transport-scoped `ALLBlueBle` entrypoint (`open`, `devices`, `discover`).
- Android plugin bridge (`io.allblue.android`: `ALLBlueAndroidHost` and
  `ALLBlueBleBridge`) with scoped Android 12+ (`BLUETOOTH_SCAN`,
  `BLUETOOTH_CONNECT`) and legacy Android <= 11 permissions.
- Apple CocoaPods and Swift Package Manager manifests referencing
  `ALLBlue.xcframework`, `CoreBluetooth`, and `PrivacyInfo.xcprivacy`.
- Flutter Web Bluetooth (`navigator.bluetooth`) driver backed by the 26
  `allblue_wasm_*` linear-memory exports from `allblue_wasm.wasm` with full
  Broadcast-Tee isolation, `WriteMode.ivtFf03`, and `WriteMode.customFlow = 1000`.
