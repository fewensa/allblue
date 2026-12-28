# Changelog

## 0.4.5

- Prevent native callbacks from calling a destroyed Dart isolate after Flutter Hot Restart. Reclaim abandoned subscriptions even when no events arrive.

## 0.4.4

- Keep one CoreBluetooth manager alive per Apple adapter watch.
- Release temporary iOS hotspot configurations on the last close, including already associated networks, and improve cleanup after cancelled joins.

## 0.4.3

- Update pinned native library version to v0.4.3 with UDP probe error isolation, target deduplication, and burst staggering.

## 0.4.2

- Allow explicit LAN operations on configured iOS hosts and preserve UDP when checking hotspot association.

## 0.4.1

- Synchronize package version for the ALLBlue v0.4.1 release.

## 0.4.0

- Update to the ALLBlue v0.4.0 release.

## 0.3.1

- Skip the Native Assets build hook for HarmonyOS NEXT (OHOS). The Flutter plugin stages the ABI-specific libraries with the Dart callbacks already in liballblue.so.
- Start and stop BLE and Bluetooth Classic discovery on worker isolates when using the HarmonyOS host.

## 0.3.0

- Support HarmonyOS NEXT (OHOS) `liballblue.so` dynamic fallback alongside existing Native Assets hooks, including the six embedded `allblue_dart_*` bridge callbacks.

## 0.2.11

- Clean NUL-padded display metadata and keep native snapshots and discovery watchers working when an individual record cannot be represented.

## 0.2.10

- Synchronize package version for the ALLBlue v0.2.10 release.

## 0.2.9

- Synchronize package version for the ALLBlue v0.2.9 release.

## 0.2.8

- Watch Wi-Fi hotspot session state and use the shared Local Network access request.

## 0.2.7

- Synchronize package versions for the ALLBlue 0.2.7 release.

## 0.2.6

- Expose native discovery activity and retain the terminal disconnect cause for channel observers.

## 0.2.5

- Synchronize package versions for ALLBlue 0.2.5.

## 0.2.4

- Synchronize package versions for ALLBlue 0.2.4.

## 0.2.3

- Synchronize package versions for ALLBlue 0.2.3.

## 0.2.2

- Synchronize package versions for ALLBlue 0.2.2.

## 0.2.1

- Report caller cancellation as `-11` across SDKs. Native WatchHub subscribers now receive data through independent queues.

## 0.2.0

- Resolve native ALLBlue libraries from the v0.2.0 release.

## 0.1.1

- Cross-platform packaging, compatibility, packet watcher, and documentation updates.

## 0.1.0

- Initial Dart workspace core package, Native Assets build hook, FFI bindings,
  worker-isolate channel bridge, and doorbell watchers.
