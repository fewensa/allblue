# allblue_classic

Modular Bluetooth Classic (RFCOMM SPP and Apple ExternalAccessory MFi)
transport plugin for ALLBlue.

## Features

- Re-exports `ClassicEndpoint` and `ClassicDetail` alongside the
  transport-scoped `ALLBlueClassic` entrypoint (`open`, `devices`, `discover`).
- Android plugin bridge (`io.allblue.android`: `ALLBlueAndroidHost` and
  `ALLBlueClassicBridge`) with scoped Bluetooth Classic permissions.
- Apple CocoaPods and Swift Package Manager manifests referencing
  `ALLBlue.xcframework`, `ExternalAccessory` (iOS), `IOBluetooth` (macOS), and
  `PrivacyInfo.xcprivacy`.
- Clean `UnsupportedError` Web runtime (`ClassicWebDriver`) because browsers do
  not expose Bluetooth Classic RFCOMM or MFi APIs.
