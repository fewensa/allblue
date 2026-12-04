# Android USB Host smoke

This instrumentation app loads the source-built JNI and Rust libraries, registers
the shared Android host, compares Java SDK USB discovery with the framework's
`UsbManager`, opens and closes the typed hotplug watcher, and checks that opening
a missing attachment ID returns `NotFound`. It can run with zero attached devices.

Supply a directory containing `<abi>/liballblue.so` and
`<abi>/liballblue_jni.so` built for the device or emulator from the same
source checkout. Build the JNI bridge with the Android NDK toolchain from
`jvm/allblue-jni/src/main/native`. From the repository root, for a connected
test target selected with `ANDROID_SERIAL`, run:

```sh
jvm/gradlew -p tests/android-usb-host -PusbSmokeJniLibs="$USB_SMOKE_LIBS" assembleDebug
adb install -r tests/android-usb-host/build/outputs/apk/debug/android-usb-host-smoke-debug.apk
adb shell am instrument -w io.allblue.usbtest/.UsbHostSmoke
```

Success reports the API level, device count, watcher operation, and absent-ID
result with instrumentation code -1. The emulator verifies native loading and
routing. Grant UI, physical unplug while I/O is active, and read/write exchange
require an Android USB Host with a connected fixture.
