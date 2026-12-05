package io.allblue.android;

import static io.allblue.android.ALLBlueBluetoothAccess.*;
import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.app.Activity;
import android.app.Application;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.os.Looper;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.LooperMode;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
@LooperMode(LooperMode.Mode.PAUSED)
public class LocalNetworkAccessTest {
    private static final String PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK";
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private Application app;
    private Activity activity;

    @Before public void initialize() {
        app = RuntimeEnvironment.getApplication();
        activity = Robolectric.buildActivity(Activity.class).setup().get();
        ALLBlueAndroidHost.initialize(app);
        ALLBlueAndroidHost.setCurrentActivity(activity);
        ALLBlueAndroidHost.setSdkIntForTesting(37);
        app.getApplicationInfo().targetSdkVersion = 37;
        shadowOf(app).denyPermissions(PERMISSION);
    }

    @After public void cleanup() {
        ALLBlueAndroidHost.setCurrentActivity(null);
        ALLBlueAndroidHost.resetForTesting();
        worker.shutdownNow();
    }

    private void declarePermission() throws Exception {
        PackageInfo pkg = app.getPackageManager().getPackageInfo(app.getPackageName(), PackageManager.GET_PERMISSIONS);
        pkg.requestedPermissions = new String[] { PERMISSION };
        pkg.requestedPermissionsFlags = new int[] { 0 };
        shadowOf(app.getPackageManager()).installPackage(pkg);
    }

    private int request() throws Exception {
        return worker.submit(() -> begin(5, 0, "", true)).get(2, TimeUnit.SECONDS);
    }

    @Test public void apiAndTargetThresholdsKeepLegacyInternetCompatibility() throws Exception {
        shadowOf(app).grantPermissions(android.Manifest.permission.INTERNET);
        assertEquals(-1 - CONFIGURATION, begin(5, 0, "", false));
        // Native code sends the targetless predicate for a verified on-link peer.
        assertEquals(0, lanAllowed("", 0));
        ALLBlueAndroidHost.setSdkIntForTesting(36);
        assertEquals(-1 - READY, request());
        assertEquals(1, lanAllowed("", 0));
        assertEquals(1, lanAllowed("8.8.8.8", 0));
        ALLBlueAndroidHost.setSdkIntForTesting(37);
        app.getApplicationInfo().targetSdkVersion = 36;
        assertEquals(-1 - READY, request());
        assertEquals(1, lanAllowed("", 0));
        assertTrue(activity.getFragmentManager().getFragments().isEmpty());
    }

    @Test public void silentStatusAndGateRecheckSettingsChanges() throws Exception {
        declarePermission();
        assertEquals(-1 - NEEDED, begin(5, 0, "", false));
        shadowOf(Looper.getMainLooper()).idle();
        assertTrue(activity.getFragmentManager().getFragments().isEmpty());
        assertEquals(0, lanAllowed("", 0));
        assertEquals(0, lanAllowed("fe80::1", 0));
        assertEquals(1, lanAllowed("127.0.0.1", 0));
        assertEquals(1, lanAllowed("8.8.8.8", 0));
        ALLBlueAndroidHost.setCurrentActivity(null);
        assertEquals(-1 - UNAVAILABLE, request());
        shadowOf(app).grantPermissions(PERMISSION);
        assertEquals(-1 - READY, begin(5, 0, "", false));
        assertEquals(-1 - READY, request());
        assertEquals(1, lanAllowed("", 0));
        shadowOf(app).denyPermissions(PERMISSION);
        assertEquals(-1 - NEEDED, begin(5, 0, "", false));
    }

    @Test public void foregroundDialogReportsDenialGrantAndDetach() throws Exception {
        declarePermission();
        int denied = request();
        assertTrue(denied > 0);
        assertEquals(denied, request());
        deliver(PackageManager.PERMISSION_DENIED);
        assertEquals(DENIED, poll(denied, 0));
        release(denied);
        release(denied);

        int cancelled = request();
        ALLBlueAndroidHost.setCurrentActivity(null);
        assertEquals(CANCELLED, poll(cancelled, 0));
        release(cancelled);

        ALLBlueAndroidHost.setCurrentActivity(activity);
        int granted = request();
        shadowOf(Looper.getMainLooper()).idle();
        shadowOf(app).grantPermissions(PERMISSION);
        deliver(PackageManager.PERMISSION_GRANTED);
        assertEquals(READY, poll(granted, 0));
        release(granted);
    }

    private void deliver(int grant) {
        shadowOf(Looper.getMainLooper()).idle();
        ALLBluePermissionFragment dialog = (ALLBluePermissionFragment) activity.getFragmentManager().getFragments().get(0);
        dialog.onRequestPermissionsResult(1, new String[] { PERMISSION }, new int[] { grant });
        shadowOf(Looper.getMainLooper()).idle();
    }
}
