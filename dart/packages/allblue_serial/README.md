# allblue_serial

Modular Serial / UART transport plugin for ALLBlue.

## Features

- Re-exports `SerialEndpoint`, `SerialDetail`, `SerialParity`,
  `SerialStopBits`, and `SerialFlowControl` alongside the transport-scoped
  `ALLBlueSerial` entrypoint (`open`, `devices`, `discover`).
- Android plugin bridge (`io.allblue.android`: `ALLBlueAndroidHost` and
  `ALLBlueUsbBridge`) reusing USB Host permission & `android_fd` handoff for
  Android USB-UART adapters.
- Apple CocoaPods and Swift Package Manager manifests referencing
  `ALLBlue.xcframework`, `IOKit`, and `PrivacyInfo.xcprivacy`.
- Flutter Web Serial (`navigator.serial`) `ReadableStream`/`WritableStream`
  driver backed by the 26 `allblue_wasm_*` exports from `allblue_wasm.wasm`.
