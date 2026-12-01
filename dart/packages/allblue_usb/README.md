# allblue_usb

Modular USB transport plugin for ALLBlue.

## Features

- Re-exports `UsbEndpoint`, `UsbBackend`, and `UsbDetail` alongside the
  transport-scoped `ALLBlueUsb` entrypoint (`open`, `devices`, `discover`).
- Android plugin bridge (`io.allblue.android`: `ALLBlueAndroidHost` and
  `ALLBlueUsbBridge`) for USB Host permission prompts and `android_fd` handoff
  without pulling Bluetooth manifests or permissions.
- Apple CocoaPods and Swift Package Manager manifests referencing
  `ALLBlue.xcframework`, `IOKit`, and `PrivacyInfo.xcprivacy`.
- Flutter WebUSB (`navigator.usb`) bulk-endpoint driver backed by the 26
  `allblue_wasm_*` exports from `allblue_wasm.wasm`.
