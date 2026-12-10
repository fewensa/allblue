# Native distribution profiles

Use the full profile unless your app only needs some of the transports. Each
profile uses the same SDK API and C ABI. Bluetooth includes both BLE and
Classic in every official native package.

| Profile | Android | iOS | macOS |
| --- | --- | --- | --- |
| Full (`allblue`) | BLE, Classic, net, USB | BLE, Classic, net | BLE, Classic, net, USB, serial |
| Wireless | BLE, Classic, net | BLE, Classic, net | BLE, Classic, net |
| Bluetooth | BLE, Classic | BLE, Classic | BLE, Classic |
| Net | Net | Net | Net |

On Android the full profile is already the mobile all-in-one bundle. USB
includes supported Android USB Host devices and USB-serial adapters. Native
desktop serial is available in the full desktop profile.

Call your SDK's synchronous transport query (for example
`ALLBlue.supportedTransports` in Swift and Dart, or
`allblue_supported_transports()` in C) to check the loaded binary. The query
describes the package and platform. Check runtime permissions and hardware
separately. Explicit requests for omitted transports return the existing
Unsupported status with a message identifying the package restriction.

## Archives and download sizes

All full universal archives retain their existing names. A release with splits
adds the following names for each profile. Replace `<package>` with
`allblue`, `allblue-wireless`, `allblue-bluetooth`, or `allblue-net`.
Use the release version for `<version>`.

| Archive suffix | Slices |
| --- | --- |
| `android-universal.aar` | arm64-v8a, armeabi-v7a, x86_64, x86 |
| `android-arm.aar` | arm64-v8a, armeabi-v7a |
| `android-arm64.aar` | arm64-v8a |
| `apple-universal.xcframework.zip` | iOS device, iOS Simulator, macOS |
| `ios.xcframework.zip` | iOS device and iOS Simulator |

Measured archive downloads from the release rehearsal after #379 and #380, in bytes.

| Profile | Android universal | Android ARM | Android ARM64 | Apple universal | iOS only |
| --- | ---: | ---: | ---: | ---: | ---: |
| Full | 1,466,341 | 868,364 | 607,914 | 1,606,146 | 887,404 |
| Wireless | 1,249,519 | 765,126 | 553,708 | 1,477,380 | 877,499 |
| Bluetooth | 979,928 | 636,356 | 486,413 | 1,101,730 | 648,929 |
| Net | 1,008,564 | 651,959 | 493,911 | 887,109 | 538,616 |

A filename looks like `allblue-wireless-v<version>-android-arm64.aar`.
Release builds enforce profile- and target-specific size budgets relative to
the same release's full universal archive. For actual download bytes and SHA-256 values, read the
`size_bytes` and `sha256` fields in the release's `manifest.json`.
`SHA256SUMS.txt` also covers each archive. The byte counts describe downloads.
Installed app size depends on the linker and which slices the app ships.

The published v0.2.8 full downloads are 1,522,604 bytes for Android universal
and 1,678,097 bytes for Apple universal. This release predates the split
archives. Use the same release's full universal artifact when comparing a
split package's size.

## Maven coordinates

Each artifact below uses group `io.allblue` and the matching SDK version.

| Profile | Universal | ARM | ARM64 |
| --- | --- | --- | --- |
| Full | `allblue-android` | `allblue-android-arm` | `allblue-android-arm64` |
| Wireless | `allblue-android-wireless` | `allblue-android-wireless-arm` | `allblue-android-wireless-arm64` |
| Bluetooth | `allblue-android-bluetooth` | `allblue-android-bluetooth-arm` | `allblue-android-bluetooth-arm64` |
| Net | `allblue-android-net` | `allblue-android-net-arm` | `allblue-android-net-arm64` |

## SDK selection

- **Android Java/Kotlin.** Keep `io.allblue:allblue-android` for full universal.
  Use `io.allblue:allblue-android-wireless-arm64:<version>` for a 64-bit ARM
  wireless-only app. Use `-arm` for both ARM ABIs and the universal variant
  for x86 emulators. Include one Android AAR per app.
- **SwiftPM.** Keep `ALLBlue` for full universal, or select `ALLBlueIOS` for
  full iOS. The grouped products are `ALLBlueWireless`, `ALLBlueBluetooth`,
  and `ALLBlueNet`. Add `IOS` to any of those names for the iOS-only archive.
  Select one ALLBlue product and keep `import ALLBlue`.
- **Dart/Flutter.** The default is `full`. Set `ALLBLUE_NATIVE_PROFILE` in
  the hook's user defines or environment. The hook chooses the smallest
  matching pinned archive for Android and iOS. When using an older release,
  it uses that release's pinned universal archive. Grouped prebuilt profiles
  are available on Android, iOS and macOS.
- **Rust.** Use Cargo's default features for full. For a profile, specify
  `default-features = false, features = ["wireless"]` for the `allblue`
  dependency. Other options are `bluetooth`, `net`, and `mobile`
  (wireless plus USB where available).
- **C/C++ and other native bindings.** Link the matching archive when the
  toolchain targets Android or Apple. For desktop source builds, pass
  `--no-default-features --features wireless` to the `allblue-ffi` Cargo
  build and point the SDK's `ALLBLUE_LIB_DIR` override to the resulting
  shared library where supported. Existing Go, Python, TypeScript, .NET
  and Zig packages still ship or resolve their full native defaults.

## HarmonyOS / OpenHarmony (OHOS) archives

Starting with `0.3.0`, each release also publishes full-transport HarmonyOS /
OpenHarmony (API 12+) native assets built with the OpenHarmony NDK for
`arm64-v8a` (`aarch64-unknown-linux-ohos`) and `x86_64`
(`x86_64-unknown-linux-ohos`):

| Asset | Contents |
| --- | --- |
| `allblue-v<version>-ohos-arm64-v8a.tar.gz` | `lib/{liballblue.so,liballblue_hid.so,liballblue_ohos_napi.so}` and `include/allblue/{allblue.h,allblue_hid.h,allblue_ohos.h}` |
| `allblue-v<version>-ohos-x86_64.tar.gz` | `lib/{liballblue.so,liballblue_hid.so,liballblue_ohos_napi.so}` and `include/allblue/{allblue.h,allblue_hid.h,allblue_ohos.h}` |
| `allblue-v<version>-ohos-arkts.har` | Self-contained ArkTS HAR (`@allbluex/allblue`) with `package/libs/{arm64-v8a,x86_64}/*.so` byte-identical to the per-ABI archives |

`liballblue.so` and `liballblue_hid.so` depend only on the pure-C Host VTable
(`allblue_ohos.h`) with zero `libace_napi.z.so` dependency. `liballblue.so`
also exports the six `allblue_dart_*` bridge symbols for Flutter OHOS.

- **ArkTS apps.** Install `allblue-v<version>-ohos-arkts.har` directly in
  `oh-package.json5` and call `AllblueOhosHost.install(context)` before opening
  hardware channels.
- **Flutter OHOS apps.** Depend on the existing `allblue_flutter` package (no
  new pub package is required). Its `ohos/hvigorfile.ts` stages both ABIs from
  the SHA-256 pinned per-ABI `.tar.gz` archives recorded in
  `ohos/native_hashes.ts`, honoring `ALLBLUE_LIB_DIR`, `ALLBLUE_MIRROR_URL`,
  `ALLBLUE_CACHE_DIR`, and `ALLBLUE_OFFLINE=1`.
