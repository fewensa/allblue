# Changelog

## 0.4.5

- Prevent native callbacks from calling a destroyed Dart isolate after Flutter Hot Restart. Reclaim abandoned subscriptions even when no events arrive.

## 0.4.4

- Keep one CoreBluetooth manager alive per Apple adapter watch.
- Release temporary iOS hotspot configurations on the last close, including already associated networks, and improve cleanup after cancelled joins.

## 0.4.3

- Isolate non-fatal UDP probe send errors, deduplicate shared probe targets, and stagger initial bursts in network discovery.

## 0.4.2

- Allow explicit network discovery and TCP or UDP opens on configured iOS hosts with the default interaction setting.

## 0.4.1

- Synchronize package version for the ALLBlue v0.4.1 release.

## 0.4.0

- Update to the ALLBlue v0.4.0 release.

## 0.3.1

- Synchronize package version for the ALLBlue v0.3.1 release.

## 0.3.0

- Add full HarmonyOS NEXT (OpenHarmony API 12+) support across BLE, Bluetooth Classic, USB, Serial, Net, and standalone HID for `arm64-v8a` and `x86_64`, alongside the native ArkTS SDK (`.har`) and zero-new-package Flutter OHOS integration.

## 0.2.11

- Keep native and browser discovery running when a device reports NUL-padded text or another record cannot be represented.

## 0.2.10

- Synchronize package version for the ALLBlue v0.2.10 release.

## 0.2.9

- Synchronize package version for the ALLBlue v0.2.9 release.

## 0.2.8

- Observe a device hotspot session and request Local Network access from supported app hosts.

## 0.2.7

- Synchronize package versions for the ALLBlue 0.2.7 release.

## 0.2.6

- Open selected endpoints with the 0.2.6 core and transport packages. The release includes BLE observations, TCP address snapshots and discovery activity.

## 0.2.5

- Synchronize package versions for ALLBlue 0.2.5.
- The native Rust SDK adds opt-in controlled CoreBluetooth reads and an
  incremental Windows Classic WinRT watcher. Strict live-only Classic inquiry
  and physical Bluetooth acceptance remain open. (#185)

## 0.2.4

- Synchronize package versions for ALLBlue 0.2.4.
- The release pipeline publishes npm packages in dependency order, then
  waits for registry readback and verifies tarball integrity and provenance
  across the full package set. (#190)

## 0.2.3

- Synchronize package versions for ALLBlue 0.2.3.

## 0.2.2

- Synchronize package versions for ALLBlue 0.2.2.

## 0.2.1

- Use the 0.2.1 core and transport packages together for consistent network and radio options across SDKs.

## 0.2.0

- Update all transport dependencies and the core SDK to 0.2.0.

## 0.1.1

- Cross-platform packaging, compatibility, packet watcher, and documentation updates.

## 0.1.0

- Initial umbrella package re-exporting `allblue_core`.
