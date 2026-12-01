# allblue_hid

Standalone cross-platform Dart and Flutter SDK for discrete HID input, output,
and feature reports with zero dependency on `allblue_core`.

## Features

- Direct `dart:ffi` bindings to `c/include/allblue/allblue_hid.h` with a
  4-step SHA-256 Native Assets resolver (`hook/build.dart`) for `allblue-hid`.
- Unified 9-member `ALLBlueHidDevice` API (`devices`, `discover`, `open`,
  `writeOutputReport`, `readInputReport`, `sendFeatureReport`,
  `getFeatureReport`, `watchInputReports`, `close`).
- Identical report framing across Desktop/Mobile FFI and WebHID
  (`navigator.hid`): `reportId == 0` for unnumbered reports and `1..255` for
  numbered reports, always keeping report IDs separate from payload bytes.
- Independent Broadcast-Tee `watchInputReports()` streams that never steal
  reports from `readInputReport()`.
