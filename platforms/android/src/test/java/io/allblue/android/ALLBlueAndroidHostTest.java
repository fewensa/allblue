package io.allblue.android;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import android.app.Activity;
import android.app.Application;
import android.app.PendingIntent;
import android.bluetooth.BluetoothDevice;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import io.allblue.android.ALLBlueAndroidHost.PermissionOperation;
import io.allblue.android.ALLBlueAndroidHost.PermissionPreflightResult;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class ALLBlueAndroidHostTest {

    @BeforeEach
    void setUp() {
        ALLBlueAndroidHost.resetForTesting();
    }

    @AfterEach
    void tearDown() {
        ALLBlueAndroidHost.resetForTesting();
    }

    @Test
    void uninitializedHostReportsNotInitializedAndThrowsOnRequireContext() {
        assertFalse(ALLBlueAndroidHost.isInitialized());
        assertNull(ALLBlueAndroidHost.getContextOrNull());

        IllegalStateException error =
                assertThrows(IllegalStateException.class, ALLBlueAndroidHost::requireContext);
        assertTrue(error.getMessage().contains("ALLBlueAndroidHost.initialize"));
    }

    @Test
    void initializeRejectsNullAndExtractsApplicationContextToPreventLeaks() {
        assertThrows(NullPointerException.class, () -> ALLBlueAndroidHost.initialize(null));

        StubApplication appContext = new StubApplication(Collections.emptySet());
        StubContext uiWrapper = new StubContext(appContext, Collections.emptySet());

        ALLBlueAndroidHost.initialize(uiWrapper);

        assertTrue(ALLBlueAndroidHost.isInitialized());
        assertSame(appContext, ALLBlueAndroidHost.requireContext());
        assertSame(appContext, ALLBlueAndroidHost.getContextOrNull());
    }

    @Test
    void initializeAcceptsApplicationDuringEarlyStartupAndRejectsBrokenNonAppContext() {
        Application earlyApp =
                new Application() {
                    @Override
                    public Context getApplicationContext() {
                        return null;
                    }
                };
        ALLBlueAndroidHost.initialize(earlyApp);
        assertSame(earlyApp, ALLBlueAndroidHost.requireContext());

        ALLBlueAndroidHost.resetForTesting();
        StubContext brokenWrapper = new StubContext(null, Collections.emptySet());
        assertThrows(
                IllegalArgumentException.class,
                () -> ALLBlueAndroidHost.initialize(brokenWrapper));
        assertFalse(ALLBlueAndroidHost.isInitialized());
    }

    @Test
    void foregroundActivityReferenceIsWeaklyTrackedAndClearedOnReset() {
        Activity activity = new Activity();
        assertNull(ALLBlueAndroidHost.getCurrentActivityOrNull());

        ALLBlueAndroidHost.setCurrentActivity(activity);
        assertSame(activity, ALLBlueAndroidHost.getCurrentActivityOrNull());

        ALLBlueAndroidHost.setCurrentActivity(null);
        assertNull(ALLBlueAndroidHost.getCurrentActivityOrNull());

        ALLBlueAndroidHost.setCurrentActivity(activity);
        ALLBlueAndroidHost.resetForTesting();
        assertNull(ALLBlueAndroidHost.getCurrentActivityOrNull());
    }

    @Test
    void concurrentInitializeAndPreflightIsThreadSafe() throws Exception {
        ALLBlueAndroidHost.setSdkIntForTesting(34);
        Set<String> granted =
                new HashSet<>(
                        Arrays.asList(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT));
        StubApplication app = new StubApplication(granted);

        int workerCount = 8;
        ExecutorService pool = Executors.newFixedThreadPool(workerCount);
        CountDownLatch startGate = new CountDownLatch(1);
        try {
            List<Future<Boolean>> futures = new java.util.ArrayList<>();
            for (int i = 0; i < workerCount; i++) {
                futures.add(
                        pool.submit(
                                () -> {
                                    startGate.await(5, TimeUnit.SECONDS);
                                    for (int iter = 0; iter < 250; iter++) {
                                        StubContext wrapper = new StubContext(app, granted);
                                        ALLBlueAndroidHost.initialize(wrapper);
                                        if (ALLBlueAndroidHost.requireContext() != app) {
                                            return false;
                                        }
                                        if (!ALLBlueAndroidHost.preflightBleScanAndConnect()
                                                .isGranted()) {
                                            return false;
                                        }
                                    }
                                    return true;
                                }));
            }
            startGate.countDown();
            for (Future<Boolean> future : futures) {
                assertTrue(future.get(10, TimeUnit.SECONDS));
            }
        } finally {
            pool.shutdownNow();
        }
    }

    @Test
    void android12PlusPermissionMatrixCoversScanAndConnectOperations() {
        ALLBlueAndroidHost.setSdkIntForTesting(31);
        Set<String> onlyScan =
                Collections.singleton(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN);
        ALLBlueAndroidHost.initialize(new StubApplication(onlyScan));

        PermissionPreflightResult bleScan = ALLBlueAndroidHost.preflightBleScan();
        assertTrue(bleScan.isGranted());
        assertTrue(bleScan.isHostInitialized());
        assertEquals(31, bleScan.getSdkInt());
        assertEquals("", bleScan.getDiagnosticMessage());
        assertArrayEquals(
                new String[] {ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN},
                bleScan.getRequiredPermissionsArray());
        assertEquals(0, bleScan.getMissingPermissionsArray().length);

        PermissionPreflightResult cancelDiscovery =
                ALLBlueAndroidHost.preflightClassicCancelDiscovery();
        assertTrue(cancelDiscovery.isGranted());

        PermissionPreflightResult bleConnect = ALLBlueAndroidHost.preflightBleConnect();
        assertFalse(bleConnect.isGranted());
        assertArrayEquals(
                new String[] {ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT},
                bleConnect.getMissingPermissionsArray());
        assertTrue(
                bleConnect
                        .getDiagnosticMessage()
                        .contains(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT));

        PermissionPreflightResult classicBonded = ALLBlueAndroidHost.preflightClassicBonded();
        assertFalse(classicBonded.isGranted());
        assertEquals(
                Collections.singletonList(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT),
                classicBonded.getMissingPermissions());

        PermissionPreflightResult classicConnect = ALLBlueAndroidHost.preflightClassicConnect();
        assertFalse(classicConnect.isGranted());
        assertEquals(
                Collections.singletonList(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT),
                classicConnect.getMissingPermissions());

        PermissionPreflightResult classicDiscover = ALLBlueAndroidHost.preflightClassicDiscover();
        assertFalse(classicDiscover.isGranted());
        assertEquals(
                Arrays.asList(
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT),
                classicDiscover.getRequiredPermissions());
        assertEquals(
                Collections.singletonList(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT),
                classicDiscover.getMissingPermissions());

        PermissionPreflightResult usbHost = ALLBlueAndroidHost.preflightUsbHost();
        assertTrue(usbHost.isGranted());
        assertTrue(usbHost.getRequiredPermissions().isEmpty());
    }

    @Test
    void legacyAndroid6To11PermissionMatrixCoversLocationAndBluetoothPermissions() {
        ALLBlueAndroidHost.setSdkIntForTesting(30);
        Set<String> btWithoutLocation =
                new HashSet<>(
                        Arrays.asList(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_ADMIN));
        ALLBlueAndroidHost.initialize(new StubApplication(btWithoutLocation));

        PermissionPreflightResult bleScan = ALLBlueAndroidHost.preflightBleScan();
        assertFalse(bleScan.isGranted());
        assertEquals(
                Arrays.asList(
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH,
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_ADMIN,
                        ALLBlueAndroidHost.PERMISSION_ACCESS_FINE_LOCATION),
                bleScan.getRequiredPermissions());
        assertEquals(
                Collections.singletonList(ALLBlueAndroidHost.PERMISSION_ACCESS_FINE_LOCATION),
                bleScan.getMissingPermissions());
        assertTrue(bleScan.getDiagnosticMessage().contains("SDK 30"));

        // Direct BLE / Classic connections on Android < 31 only require BLUETOOTH.
        assertTrue(ALLBlueAndroidHost.preflightBleConnect().isGranted());
        assertTrue(ALLBlueAndroidHost.preflightClassicBonded().isGranted());
        assertTrue(ALLBlueAndroidHost.preflightClassicConnect().isGranted());
        assertTrue(ALLBlueAndroidHost.preflightClassicCancelDiscovery().isGranted());

        // Granting ACCESS_FINE_LOCATION satisfies BLE_SCAN and CLASSIC_DISCOVER on API 30.
        Set<String> fullLegacyPerms = new HashSet<>(btWithoutLocation);
        fullLegacyPerms.add(ALLBlueAndroidHost.PERMISSION_ACCESS_FINE_LOCATION);
        ALLBlueAndroidHost.initialize(new StubApplication(fullLegacyPerms));
        assertTrue(ALLBlueAndroidHost.preflightBleScan().isGranted());
        assertTrue(ALLBlueAndroidHost.preflightBleScanAndConnect().isGranted());
        assertTrue(ALLBlueAndroidHost.preflightClassicDiscover().isGranted());
    }

    @Test
    void legacyAndroidPre23ScanDoesNotRequireFineLocation() {
        PermissionPreflightResult pre23Scan =
                ALLBlueAndroidHost.preflight(
                        PermissionOperation.BLE_SCAN,
                        22,
                        permission ->
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH.equals(permission)
                                        || ALLBlueAndroidHost.PERMISSION_BLUETOOTH_ADMIN.equals(
                                                permission));
        assertTrue(pre23Scan.isGranted());
        assertEquals(
                Arrays.asList(
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH,
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_ADMIN),
                pre23Scan.getRequiredPermissions());
    }

    @Test
    void preflightNeverThrowsAcrossJniWhenUninitializedOrSecurityExceptionOccurs() {
        ALLBlueAndroidHost.setSdkIntForTesting(34);

        PermissionPreflightResult uninitializedBle = ALLBlueAndroidHost.preflightBleScan();
        assertFalse(uninitializedBle.isGranted());
        assertFalse(uninitializedBle.isHostInitialized());
        assertEquals(
                Collections.singletonList(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN),
                uninitializedBle.getMissingPermissions());
        assertTrue(uninitializedBle.getDiagnosticMessage().contains("not initialized"));

        PermissionPreflightResult uninitializedUsb = ALLBlueAndroidHost.preflightUsbHost();
        assertFalse(uninitializedUsb.isGranted());
        assertFalse(uninitializedUsb.isHostInitialized());

        PermissionPreflightResult nullOp = ALLBlueAndroidHost.preflight(null);
        assertFalse(nullOp.isGranted());
        assertEquals("UNKNOWN", nullOp.getOperationName());

        Application throwingContext =
                new Application() {
                    @Override
                    public Context getApplicationContext() {
                        return this;
                    }

                    @Override
                    public int checkPermission(String permission, int pid, int uid) {
                        throw new SecurityException("Binder IPC rejected");
                    }
                };
        ALLBlueAndroidHost.initialize(throwingContext);

        PermissionPreflightResult trapped = ALLBlueAndroidHost.preflightBleConnect();
        assertFalse(trapped.isGranted());
        assertTrue(trapped.isHostInitialized());
        assertEquals(
                Collections.singletonList(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT),
                trapped.getMissingPermissions());
        assertTrue(trapped.getDiagnosticMessage().contains("SecurityException: Binder IPC rejected"));
    }

    @Test
    void preflightResultValueObjectIsImmutableAndSupportsEquality() {
        PermissionPreflightResult a =
                ALLBlueAndroidHost.preflight(
                        PermissionOperation.BLE_SCAN_AND_CONNECT, 33, permission -> false);
        PermissionPreflightResult b =
                ALLBlueAndroidHost.preflight(
                        PermissionOperation.BLE_SCAN_AND_CONNECT, 33, permission -> false);

        assertEquals(a, b);
        assertEquals(a.hashCode(), b.hashCode());
        assertTrue(a.toString().contains("BLE_SCAN_AND_CONNECT"));
        assertThrows(
                UnsupportedOperationException.class,
                () -> a.getRequiredPermissions().add("extra"));
        assertThrows(
                UnsupportedOperationException.class,
                () -> a.getMissingPermissions().add("extra"));
    }

    @Test
    void pendingIntentAndReceiverHelpersAdaptAcrossApiLevels() {
        AtomicInteger registeredFlags = new AtomicInteger(-1);
        AtomicInteger legacyRegisterCalls = new AtomicInteger(0);
        AtomicInteger packageNameQueries = new AtomicInteger(0);
        Application app =
                new Application() {
                    @Override
                    public Context getApplicationContext() {
                        return this;
                    }

                    @Override
                    public String getPackageName() {
                        packageNameQueries.incrementAndGet();
                        return "io.allblue.sample";
                    }

                    @Override
                    public Intent registerReceiver(
                            BroadcastReceiver receiver, IntentFilter filter) {
                        legacyRegisterCalls.incrementAndGet();
                        return null;
                    }

                    @Override
                    public Intent registerReceiver(
                            BroadcastReceiver receiver, IntentFilter filter, int flags) {
                        registeredFlags.set(flags);
                        return null;
                    }
                };
        ALLBlueAndroidHost.initialize(app);

        BroadcastReceiver noopReceiver =
                new BroadcastReceiver() {
                    @Override
                    public void onReceive(Context context, Intent intent) {}
                };
        IntentFilter filter = new IntentFilter("io.allblue.USB_PERMISSION");

        ALLBlueAndroidHost.setSdkIntForTesting(30);
        assertEquals(
                PendingIntent.FLAG_UPDATE_CURRENT,
                ALLBlueAndroidHost.mutablePendingIntentFlags(PendingIntent.FLAG_UPDATE_CURRENT));
        ALLBlueAndroidHost.registerUnexportedReceiver(noopReceiver, filter);
        assertEquals(1, legacyRegisterCalls.get());
        assertEquals(-1, registeredFlags.get());

        ALLBlueAndroidHost.setSdkIntForTesting(34);
        assertEquals(
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_MUTABLE,
                ALLBlueAndroidHost.mutablePendingIntentFlags(PendingIntent.FLAG_UPDATE_CURRENT));
        ALLBlueAndroidHost.registerUnexportedReceiver(noopReceiver, filter);
        assertEquals(Context.RECEIVER_NOT_EXPORTED, registeredFlags.get());
        assertNotNull(ALLBlueAndroidHost.createExplicitPackageIntent("io.allblue.USB_PERMISSION"));
        assertEquals(1, packageNameQueries.get());
        assertThrows(
                NullPointerException.class,
                () -> ALLBlueAndroidHost.createExplicitPackageIntent(null));

        IntentFilter bluetoothFilter = new IntentFilter(BluetoothDevice.ACTION_FOUND);
        registeredFlags.set(-1);
        ALLBlueAndroidHost.setSdkIntForTesting(32);
        ALLBlueAndroidHost.registerExportedReceiver(noopReceiver, bluetoothFilter);
        assertEquals(2, legacyRegisterCalls.get());
        assertEquals(-1, registeredFlags.get());

        ALLBlueAndroidHost.setSdkIntForTesting(33);
        assertThrows(
                NullPointerException.class,
                () -> ALLBlueAndroidHost.registerExportedReceiver(null, bluetoothFilter));
        assertThrows(
                NullPointerException.class,
                () -> ALLBlueAndroidHost.registerExportedReceiver(noopReceiver, null));
        assertEquals(-1, registeredFlags.get());

        ALLBlueAndroidHost.registerExportedReceiver(noopReceiver, bluetoothFilter);
        assertEquals(Context.RECEIVER_EXPORTED, registeredFlags.get());
        assertEquals(2, legacyRegisterCalls.get());
    }

    private static final class StubApplication extends Application {
        private final Set<String> grantedPermissions;

        StubApplication(Set<String> grantedPermissions) {
            this.grantedPermissions = grantedPermissions;
        }

        @Override
        public Context getApplicationContext() {
            return this;
        }

        @Override
        public int checkPermission(String permission, int pid, int uid) {
            return grantedPermissions.contains(permission)
                    ? PackageManager.PERMISSION_GRANTED
                    : PackageManager.PERMISSION_DENIED;
        }
    }

    private static final class StubContext extends ContextWrapper {
        private final Context appContext;
        private final Set<String> grantedPermissions;

        StubContext(Context appContext, Set<String> grantedPermissions) {
            super(null);
            this.appContext = appContext;
            this.grantedPermissions = grantedPermissions;
        }

        @Override
        public Context getApplicationContext() {
            return appContext;
        }

        @Override
        public int checkPermission(String permission, int pid, int uid) {
            return grantedPermissions.contains(permission)
                    ? PackageManager.PERMISSION_GRANTED
                    : PackageManager.PERMISSION_DENIED;
        }
    }
}
