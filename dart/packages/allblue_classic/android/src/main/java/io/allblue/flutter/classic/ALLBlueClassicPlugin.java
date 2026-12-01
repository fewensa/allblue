package io.allblue.flutter.classic;

import android.app.Activity;
import android.content.Context;
import io.allblue.android.ALLBlueAndroidHost;
import io.allblue.android.ALLBlueClassicBridge;

/**
 * Android host bridge wiring Flutter lifecycle callbacks to
 * {@link ALLBlueAndroidHost} and {@link ALLBlueClassicBridge} in {@code io.allblue.android}.
 */
public final class ALLBlueClassicPlugin {
    private ALLBlueClassicPlugin() {}

    /** Initializes the shared Android host context for Classic RFCOMM JNI calls. */
    public static void attachContext(Context applicationContext) {
        ALLBlueAndroidHost.initialize(applicationContext);
    }

    /** Updates the foreground activity reference for runtime permission prompts. */
    public static void setActivity(Activity activity) {
        ALLBlueAndroidHost.setCurrentActivity(activity);
    }

    /** Preflights Android Bluetooth Classic connect permissions. */
    public static ALLBlueAndroidHost.PermissionPreflightResult preflightPermissions() {
        return ALLBlueAndroidHost.preflightPermissions(
                ALLBlueAndroidHost.PermissionOperation.CLASSIC_CONNECT);
    }

    /** Exposes the native Classic bridge class so R8/ProGuard retains JNI entrypoints. */
    public static Class<ALLBlueClassicBridge> bridgeClass() {
        return ALLBlueClassicBridge.class;
    }
}
