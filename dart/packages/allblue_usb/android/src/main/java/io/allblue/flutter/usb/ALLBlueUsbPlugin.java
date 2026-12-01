package io.allblue.flutter.usb;

import android.content.Context;
import android.hardware.usb.UsbDevice;
import io.allblue.android.ALLBlueAndroidHost;
import io.allblue.android.ALLBlueUsbBridge;
import java.util.List;

/**
 * Android host bridge wiring Flutter USB Host setup to
 * {@link ALLBlueAndroidHost} and {@link ALLBlueUsbBridge} in {@code io.allblue.android}.
 */
public final class ALLBlueUsbPlugin {
    private ALLBlueUsbPlugin() {}

    /** Initializes the shared Android host context for USB Host enumeration. */
    public static void attachContext(Context applicationContext) {
        ALLBlueAndroidHost.initialize(applicationContext);
    }

    /** Returns the current snapshot of attached Android USB Host devices. */
    public static List<ALLBlueUsbBridge.DeviceInfo> devices() {
        return ALLBlueUsbBridge.devices();
    }

    /** Requests runtime Android USB Host permission on a background thread. */
    public static int requestPermission(UsbDevice device, long timeoutMillis) {
        return ALLBlueUsbBridge.requestPermission(device, timeoutMillis);
    }

    /** Exposes the native USB bridge class so R8/ProGuard retains JNI entrypoints. */
    public static Class<ALLBlueUsbBridge> bridgeClass() {
        return ALLBlueUsbBridge.class;
    }
}
