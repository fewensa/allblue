# Changelog

## 0.4.5

- Deliver HID events through Dart ports and retire abandoned watchers after isolate shutdown.

## 0.4.4

- Synchronize the package and its native dependencies with ALLBlue v0.4.4.

## 0.4.3

- Synchronize the package and its native dependencies with ALLBlue v0.4.3.

## 0.4.2

- Synchronize the package and its native dependencies with ALLBlue v0.4.2.

## 0.4.1

- Synchronize package version for the ALLBlue v0.4.1 release.

## 0.4.0

- Update to the ALLBlue v0.4.0 release.

## 0.3.1

- Synchronize package version for the ALLBlue v0.3.1 release.

## 0.3.0

- Support HarmonyOS NEXT (OHOS) `liballblue_hid.so` dynamic fallback with API 16+ USB interrupt transfers and API 12+ control-transfer fallback.

## 0.2.11

- Clean NUL-padded HID descriptors and keep discovery running after records with unrepresentable IDs or paths.

## 0.2.10

- Synchronize package version for the ALLBlue v0.2.10 release.

## 0.2.9

- Synchronize package version for the ALLBlue v0.2.9 release.

## 0.2.8

- Synchronize this package with ALLBlue 0.2.8.

## 0.2.7

- Synchronize package versions for the ALLBlue 0.2.7 release.

## 0.2.6

- Expose shared discovery activity for overlapping WebHID watchers.

## 0.2.5

- Synchronize package versions for ALLBlue 0.2.5.

## 0.2.4

- Synchronize package versions for ALLBlue 0.2.4.

## 0.2.3

- Synchronize package versions for ALLBlue 0.2.3.

## 0.2.2

- Synchronize package versions for ALLBlue 0.2.2.

## 0.2.1

- Resolve the standalone 0.2.1 HID library. Android consumers can obtain the HID API and native libraries from the public Maven repository.

## 0.2.0

- Resolve standalone HID native libraries from the v0.2.0 release.

## 0.1.1

- Cross-platform packaging, compatibility, packet watcher, and documentation updates.

## 0.1.0

- Initial standalone `allblue_hid` package with Native Assets 4-step SHA-256
  resolver for `liballblue_hid`, non-blocking FFI bindings to `allblue_hid.h`,
  doorbell-backed `discover()` and `watchInputReports()`, and `dart:js_interop`
  WebHID (`navigator.hid`) driver.
