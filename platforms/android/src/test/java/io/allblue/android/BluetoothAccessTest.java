package io.allblue.android;

import static io.allblue.android.ALLBlueBluetoothAccess.*;
import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

import android.app.Activity;
import android.app.Application;
import android.bluetooth.BluetoothAdapter;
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
@Config(sdk = 28)
@LooperMode(LooperMode.Mode.PAUSED)
public class BluetoothAccessTest {
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private Application app;
    private Activity activity;
    private static final String BLUETOOTH = ALLBlueAndroidHost.PERMISSION_BLUETOOTH;

    @Before public void initialize() {
        app = RuntimeEnvironment.getApplication();
        activity = Robolectric.buildActivity(Activity.class).setup().get();
        ALLBlueAndroidHost.initialize(app);
        ALLBlueAndroidHost.setCurrentActivity(activity);
        shadowOf(app.getPackageManager()).setSystemFeature(PackageManager.FEATURE_BLUETOOTH, true);
    }

    private void declarePermission() throws Exception {
        PackageInfo pkg = app.getPackageManager().getPackageInfo(app.getPackageName(), PackageManager.GET_PERMISSIONS);
        pkg.requestedPermissions = new String[] { BLUETOOTH };
        pkg.requestedPermissionsFlags = new int[] {0};
        shadowOf(app.getPackageManager()).installPackage(pkg);
        shadowOf(app).denyPermissions(BLUETOOTH);
    }

    private int request(String target) throws Exception {
        return worker.submit(() -> begin(2, 2, target, true)).get(2, TimeUnit.SECONDS);
    }

    @After public void cleanup() {
        ALLBlueAndroidHost.setCurrentActivity(null);
        ALLBlueAndroidHost.resetForTesting();
        worker.shutdownNow();
    }

    @Test public void passiveCheckDistinguishesSupportConfigurationGrantAndPower() throws Exception {
        assertEquals(-1 - CONFIGURATION, begin(2, 2, "A", false));
        declarePermission();
        assertEquals(-1 - NEEDED, begin(2, 2, "A", false));
        ALLBlueAndroidHost.setCurrentActivity(null);
        assertEquals(-1 - CONFIGURATION, request("A"));
        shadowOf(app).grantPermissions(BLUETOOTH);
        shadowOf(BluetoothAdapter.getDefaultAdapter()).setEnabled(false);
        assertEquals(-1 - OFF, begin(2, 2, "A", false));
        shadowOf(BluetoothAdapter.getDefaultAdapter()).setEnabled(true);
        assertEquals(-1 - READY, begin(2, 2, "A", false));
        shadowOf(app.getPackageManager()).setSystemFeature(PackageManager.FEATURE_BLUETOOTH, false);
        assertEquals(-1 - UNSUPPORTED, begin(2, 2, "A", false));
    }

    @Test public void oneDialogPerTargetAndLateResultCannotCompleteNextRequest() throws Exception {
        declarePermission();
        int a = request("A");
        assertTrue(a > 0);
        assertEquals(a, request("A"));
        int b = request("B");
        assertNotEquals(a, b);
        shadowOf(Looper.getMainLooper()).idle();
        ALLBluePermissionFragment dialog = (ALLBluePermissionFragment) activity.getFragmentManager()
                .getFragments().get(0);
        release(a);
        assertEquals(PENDING, poll(a, 0));
        release(a);
        dialog.onRequestPermissionsResult(1, new String[]{BLUETOOTH},
                new int[]{PackageManager.PERMISSION_DENIED});
        assertEquals(CANCELLED, poll(a, 0));
        assertEquals(PENDING, poll(b, 0));
        shadowOf(Looper.getMainLooper()).idle();
        ALLBluePermissionFragment next = (ALLBluePermissionFragment) activity.getFragmentManager()
                .getFragments().get(0);
        next.onRequestPermissionsResult(1, new String[]{BLUETOOTH},
                new int[]{PackageManager.PERMISSION_DENIED});
        assertEquals(DENIED, poll(b, 0));
        release(b);

        int retry = request("B");
        ALLBlueAndroidHost.setCurrentActivity(null);
        assertEquals(CANCELLED, poll(retry, 0));
        release(retry);
    }
}
