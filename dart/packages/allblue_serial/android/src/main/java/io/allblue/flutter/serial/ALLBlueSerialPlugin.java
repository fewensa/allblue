package io.allblue.flutter.serial;

import android.content.Context;
import android.hardware.usb.UsbDevice;
import io.allblue.android.ALLBlueAndroidHost;
import io.allblue.android.ALLBlueUsbBridge;
import java.util.List;

/**
 * Android host bridge reusing {@link ALLBlueAndroidHost} and
 * {@link ALLBlueUsbBridge} in {@code io.allblue.android} for Android USB-UART
 * file-descriptor handoff into {@code allblue_open_serial}.
 */
public final class ALLBlueSerialPlugin {
    private ALLBlueSerialPlugin() {}

    /** Initializes the shared Android host context for USB-UART enumeration. */
    public static void attachContext(Context applicationContext) {
        ALLBlueAndroidHost.initialize(applicationContext);
    }

    /** Returns attached Android USB devices eligible for USB-serial handoff. */
    public static List<ALLBlueUsbBridge.DeviceInfo> devices() {
        return ALLBlueUsbBridge.devices();
    }

    /** Requests runtime Android USB Host permission on a background thread. */
    public static int requestPermission(UsbDevice device, long timeoutMillis) {
        return ALLBlueUsbBridge.requestPermission(device, timeoutMillis);
    }

    /** Exposes the shared USB bridge class so R8/ProGuard retains JNI entrypoints. */
    public static Class<ALLBlueUsbBridge> bridgeClass() {
        return ALLBlueUsbBridge.class;
    }
}
