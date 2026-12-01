package io.allblue.flutter.ble;

import android.app.Activity;
import android.content.Context;
import io.allblue.android.ALLBlueAndroidHost;
import io.allblue.android.ALLBlueBleBridge;

/**
 * Android host bridge wiring Flutter lifecycle callbacks to
 * {@link ALLBlueAndroidHost} and {@link ALLBlueBleBridge} in {@code io.allblue.android}.
 */
public final class ALLBlueBlePlugin {
    private ALLBlueBlePlugin() {}

    /** Initializes the shared Android host context for native BLE JNI calls. */
    public static void attachContext(Context applicationContext) {
        ALLBlueAndroidHost.initialize(applicationContext);
    }

    /** Updates the foreground activity reference for runtime BLE permission checks. */
    public static void setActivity(Activity activity) {
        ALLBlueAndroidHost.setCurrentActivity(activity);
    }

    /** Preflights Android BLE scan and connect permissions without throwing across JNI. */
    public static ALLBlueAndroidHost.PermissionPreflightResult preflightPermissions() {
        return ALLBlueAndroidHost.preflightPermissions(
                ALLBlueAndroidHost.PermissionOperation.BLE_SCAN_AND_CONNECT);
    }

    /** Exposes the native BLE bridge class so R8/ProGuard retains JNI entrypoints. */
    public static Class<ALLBlueBleBridge> bridgeClass() {
        return ALLBlueBleBridge.class;
    }
}
