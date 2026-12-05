![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue_flutter

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

This Flutter plugin gives the native Android bridges access to the application context and the current activity. The hardware capabilities below are provided by the corresponding transport packages.

## Platform & Capability Support

| Capability | Android |
| :--- | :---: |
| **BLE** *(GATT Central)* | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ |
| **USB** *(Bulk / Vendor / Printer)* | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ |

## Add the Android host bridge

Add this package alongside the transports your Flutter Android app uses. For example, an app that communicates with a Wi-Fi device can install both packages:

```sh
flutter pub add allblue_flutter allblue_net
```

Flutter registers the plugin when the engine attaches. It loads `liballblue`, registers the application context and updates the foreground activity as activities detach or are recreated. Call the Dart transport package directly after startup.

## Android permissions

The plugin manifest declares Bluetooth, BLE, USB host and Wi-Fi hardware as optional features. Declare the permissions your app uses in its Android manifest and request runtime grants where Android requires them. For example, Android 12+ uses `BLUETOOTH_SCAN` for discovery and `BLUETOOTH_CONNECT` for connections. USB host access requires a grant for the selected peripheral. Ordinary TCP/UDP sockets require `android.permission.INTERNET`.

For a network endpoint and a complete request/reply example, see [allblue_net](https://pub.dev/packages/allblue_net).

The core and HID Native Assets hooks bundle the platform libraries on desktop and Apple platforms.

## Selecting a native profile

Use hook settings in the app's `pubspec.yaml`:

```yaml
hooks:
  user_defines:
    allblue_core:
      ALLBLUE_NATIVE_PROFILE: wireless  # full (default), wireless, bluetooth, net
```

The hook also accepts the `ALLBLUE_NATIVE_PROFILE` environment variable when
the build tool forwards it. Android ARM and iOS use the smallest matching
archive with a pinned checksum. The full profile remains the default.
[Native distribution profiles](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md)

## Transport Capabilities

The query is synchronous and does not prompt for permissions. If an older native library lacks the query, the SDK returns an empty set. In a Flutter app that also depends on `allblue`, use the Dart API in `Widget.build` to decide which device actions to show.

```dart
import 'package:allblue/allblue.dart';

final available = ALLBlue.supportedTransports;
final showBle = ALLBlue.supportsTransport(Transport.ble);
```
