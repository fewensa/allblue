# allblue_flutter

Add this package alongside your ALLBlue transport packages in a Flutter Android app.

```sh
flutter pub add allblue_flutter
```

Flutter automatically loads the native library and provides the application context and foreground activity to the Android bridges. Declare and request the permissions required by your transports. For Bluetooth on Android 12 and newer, these include `BLUETOOTH_SCAN` for discovery and `BLUETOOTH_CONNECT` for connections.

The core and HID Native Assets hooks bundle the platform libraries on desktop and Apple platforms.
