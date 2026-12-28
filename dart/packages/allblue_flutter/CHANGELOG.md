## 0.4.5

- Prevent native callbacks from calling a destroyed Dart isolate after Flutter Hot Restart. Reclaim abandoned subscriptions even when no events arrive.

## 0.4.4

- Keep one CoreBluetooth manager alive per Apple adapter watch.
- Release temporary iOS hotspot configurations on the last close, including already associated networks, and improve cleanup after cancelled joins.

## 0.4.3

- Synchronize the package and its native dependencies with ALLBlue v0.4.3.

## 0.4.2

- Use the updated iOS Local Network access checks for explicit discovery and socket opens.

## 0.4.1

- Synchronize package version for the ALLBlue v0.4.1 release.

## 0.4.0

- Update to the ALLBlue v0.4.0 release.

## 0.3.1

- Fix ArkTS strict-mode errors in the HarmonyOS NEXT (OHOS) bridges and load native serial support only where the platform supports it.
- Use the HarmonyOS BLE API’s null filter for unfiltered discovery.

## 0.3.0

- Add HarmonyOS NEXT (OHOS) Flutter plugin support inside `allblue_flutter` (zero new pub packages), bundling the shared OHOS host bridges (`platforms/ohos`) and SHA-256 pinned `arm64-v8a` / `x86_64` native resolution via `ohos/hvigorfile.ts` and `ohos/native_hashes.ts`.

## 0.2.11

- Clean NUL-padded Android BLE and Bluetooth Classic names while keeping the Flutter and native Android hosts in sync.

## 0.2.10

- Synchronize package version for the ALLBlue v0.2.10 release.
- Fix Bluetooth Classic device discovery on Android 13 and later.

## 0.2.9

- Synchronize package version for the ALLBlue v0.2.9 release.

## 0.2.8

- Support the Local Network runtime permission on Android 17 for API 37 and newer targets.

## 0.2.7

- Synchronize package versions for the ALLBlue 0.2.7 release.

## 0.2.6

- Update the Android USB host bridge and BLE advertisement handling alongside the 0.2.6 native libraries.

## 0.2.5

- Synchronize package versions for ALLBlue 0.2.5.

## 0.2.4

- Synchronize package versions for ALLBlue 0.2.4.

## 0.2.3

- Synchronize package versions for ALLBlue 0.2.3.

## 0.2.2

- Synchronize package versions for ALLBlue 0.2.2.

## 0.2.1

- Use the 0.2.1 Android host bridge. Android artifacts are published to a Maven repository that supports anonymous reads.

## 0.2.0

- Update the Android host plugin and its core SDK dependency to 0.2.0.

## 0.1.1

- Cross-platform packaging, compatibility, packet watcher, and documentation updates.

## 0.1.0

- Register the Android host for ALLBlue Flutter applications.
