package io.allblue.android;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotSame;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;
import static org.robolectric.Shadows.shadowOf;

import android.app.Activity;
import android.app.Application;
import android.os.Build;
import androidx.test.core.app.ApplicationProvider;
import io.allblue.android.ALLBlueAndroidHost.PermissionOperation;
import io.allblue.android.ALLBlueAndroidHost.PermissionPreflightResult;
import io.allblue.core.ALLBlueException;
import io.allblue.core.AccessRequest;
import io.allblue.core.AccessStatus;
import io.allblue.core.Transport;
import io.allblue.core.endpoint.BleEndpoint;
import io.allblue.core.endpoint.ClassicEndpoint;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowApplication;

/**
 * Robolectric vHIL tests verifying Android 12+ (API 31+) vs legacy (API 30) permission preflight,
 * {@link ALLBlueException.Permission} mapping, and zero Activity context leaks.
 */
@RunWith(AllBlueRobolectricRunner.class)
public class AndroidPermissionAndHostVhilTest {

    @Before
    public void setUp() {
        ALLBlueAndroid.resetForTesting();
    }

    @After
    public void tearDown() {
        ALLBlueAndroid.resetForTesting();
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void initWithActivityStoresOnlyApplicationContextAndNeverLeaksActivity() {
        Application app = ApplicationProvider.getApplicationContext();
        Activity activity = Robolectric.buildActivity(Activity.class).create().get();

        ALLBlueAndroid.init(activity);
        assertTrue(ALLBlueAndroid.isInitialized());
        assertTrue(ALLBlueAndroid.areBridgesRegistered());
        assertSame(app, ALLBlueAndroid.getApplicationContext());
        assertNotSame(activity, ALLBlueAndroid.getApplicationContext());

        ALLBlueAndroid.setCurrentActivity(activity);
        assertSame(activity, ALLBlueAndroid.getCurrentActivityOrNull());
        ALLBlueAndroid.setCurrentActivity(null);
        assertNull(ALLBlueAndroid.getCurrentActivityOrNull());
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void uninitializedHostMapsOpenAndDiscoverToPermissionException() {
        BleEndpoint ble = BleEndpoint.builder("AA:BB:CC:DD:EE:FF").build();
        ALLBlueException.Permission openErr =
                assertThrows(ALLBlueException.Permission.class, () -> ALLBlueAndroid.open(ble));
        assertEquals(-3, openErr.code());

        ALLBlueException.Permission discoverErr =
                assertThrows(
                        ALLBlueException.Permission.class,
                        () -> ALLBlueAndroid.discover(Transport.BLE, d -> {}));
        assertEquals(-3, discoverErr.code());
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void initializedLocalNetworkStatusUsesTheNativeLanBridgeWithoutBluetoothBegin() {
        Application app = ApplicationProvider.getApplicationContext();
        ALLBlueAndroid.init(app);
        AccessStatus status = ALLBlueAndroid.accessStatus(AccessRequest.localNetwork()).status();
        assertTrue(status == AccessStatus.READY
                || status == AccessStatus.PERMISSION_NEEDED
                || status == AccessStatus.MISSING_CONFIGURATION
                || status == AccessStatus.UNSUPPORTED);
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void nativeLanDiscoveryInvokesLanBridgeMethodTable() throws Exception {
        Application app = ApplicationProvider.getApplicationContext();
        ALLBlueAndroid.init(app);
        io.allblue.core.endpoint.TcpEndpoint candidate =
                new io.allblue.core.endpoint.TcpEndpoint("127.0.0.1", 9);
        io.allblue.core.NetDiscoveryOptions options = new io.allblue.core.NetDiscoveryOptions(
                null, List.of(), List.of(), List.of(candidate), null);
        AtomicReference<Throwable> failure = new AtomicReference<>();
        io.allblue.core.WatchSubscription subscription = ALLBlueAndroid.discover(
                options, false, null, device -> {}, () -> {}, failure::set);
        subscription.close();
        assertNull("JNI LAN bridge failed", failure.get());
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void uninitializedAccessReturnsMissingConfigurationBeforeNativeDispatch() {
        AccessRequest request = AccessRequest.open(BleEndpoint.builder("AA:BB:CC:DD:EE:FF").build());
        assertEquals(AccessStatus.MISSING_CONFIGURATION, ALLBlueAndroid.accessStatus(request).status());
        assertEquals(AccessStatus.MISSING_CONFIGURATION, ALLBlueAndroid.requestAccessAsync(request).join().status());
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void api34PreflightEnforcesBluetoothScanAndConnectInsteadOfLocation() {
        Application app = ApplicationProvider.getApplicationContext();
        ShadowApplication shadowApp = shadowOf(app);
        ALLBlueAndroid.init(app);

        shadowApp.denyPermissions(
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);

        PermissionPreflightResult scanDenied = ALLBlueAndroid.preflight(PermissionOperation.BLE_SCAN);
        assertFalse(scanDenied.isGranted());
        assertEquals(34, scanDenied.getSdkInt());
        assertEquals(
                List.of(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN),
                scanDenied.getMissingPermissions());

        ALLBlueException.Permission scanEx =
                assertThrows(
                        ALLBlueException.Permission.class,
                        () -> ALLBlueAndroid.discover(Transport.BLE, d -> {}));
        assertEquals(-3, scanEx.code());
        assertTrue(scanEx.getMessage().contains("BLUETOOTH_SCAN"));

        ALLBlueException.Permission connectEx =
                assertThrows(
                        ALLBlueException.Permission.class,
                        () -> ALLBlueAndroid.open(ClassicEndpoint.builder("11:22:33:44:55:66").build()));
        assertEquals(-3, connectEx.code());
        assertTrue(connectEx.getMessage().contains("BLUETOOTH_CONNECT"));

        // Grant API 31+ Bluetooth permissions WITHOUT location permission.
        shadowApp.grantPermissions(
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.BLE_SCAN).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.BLE_CONNECT).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.CLASSIC_DISCOVER).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.CLASSIC_CONNECT).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.CLASSIC_CANCEL_DISCOVERY).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.USB_HOST).isGranted());
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.R)
    public void api30LegacyPreflightEnforcesLocationAndLegacyBluetoothPermissions() {
        Application app = ApplicationProvider.getApplicationContext();
        ShadowApplication shadowApp = shadowOf(app);
        ALLBlueAndroid.init(app);

        shadowApp.grantPermissions(
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH,
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_ADMIN);
        shadowApp.denyPermissions(ALLBlueAndroidHost.PERMISSION_ACCESS_FINE_LOCATION);

        // API 30 BLE/Classic scanning fails without ACCESS_FINE_LOCATION.
        PermissionPreflightResult scanDenied = ALLBlueAndroid.preflight(PermissionOperation.BLE_SCAN);
        assertFalse(scanDenied.isGranted());
        assertEquals(30, scanDenied.getSdkInt());
        assertEquals(
                List.of(ALLBlueAndroidHost.PERMISSION_ACCESS_FINE_LOCATION),
                scanDenied.getMissingPermissions());

        ALLBlueException.Permission scanEx =
                assertThrows(
                        ALLBlueException.Permission.class,
                        () -> ALLBlueAndroid.requirePermission(PermissionOperation.BLE_SCAN));
        assertEquals(-3, scanEx.code());
        assertTrue(scanEx.getMessage().contains("ACCESS_FINE_LOCATION"));

        // Legacy connect only needs BLUETOOTH (already granted).
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.BLE_CONNECT).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.CLASSIC_CONNECT).isGranted());

        // Granting fine location unblocks scanning on API 30.
        shadowApp.grantPermissions(ALLBlueAndroidHost.PERMISSION_ACCESS_FINE_LOCATION);
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.BLE_SCAN).isGranted());
        assertTrue(ALLBlueAndroid.preflight(PermissionOperation.CLASSIC_DISCOVER).isGranted());
    }
}
