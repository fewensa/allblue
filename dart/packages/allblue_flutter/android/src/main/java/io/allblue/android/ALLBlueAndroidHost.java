package io.allblue.android;

import android.app.Activity;
import android.app.Application;
import android.app.PendingIntent;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.hardware.usb.UsbManager;
import android.os.Build;
import android.os.Process;
import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Shared Android host context registry, system-service lookup, and runtime
 * permission preflight foundation for ALLBlue native transport bridges.
 *
 * <p>Retains only the process-wide {@link Application} context (and an optional
 * {@link WeakReference} to the foreground {@link Activity}) so JNI and SDK callers
 * never leak {@link Activity} or {@link android.app.Service} instances. Permission
 * preflight methods return structured {@link PermissionPreflightResult} values
 * instead of throwing uncaught {@link SecurityException} across JNI boundaries.
 */
public final class ALLBlueAndroidHost {

    /** Classic Bluetooth permission on Android 11 (API 30) and lower. */
    public static final String PERMISSION_BLUETOOTH = "android.permission.BLUETOOTH";

    /** Bluetooth discovery/administration permission on Android 11 (API 30) and lower. */
    public static final String PERMISSION_BLUETOOTH_ADMIN = "android.permission.BLUETOOTH_ADMIN";

    /** Fine location permission required for radio scans on Android 6-11 (API 23-30). */
    public static final String PERMISSION_ACCESS_FINE_LOCATION =
            "android.permission.ACCESS_FINE_LOCATION";

    /** Nearby Bluetooth scan permission introduced in Android 12 (API 31). */
    public static final String PERMISSION_BLUETOOTH_SCAN = "android.permission.BLUETOOTH_SCAN";

    /** Nearby Bluetooth connect/bonded-device permission introduced in Android 12 (API 31). */
    public static final String PERMISSION_BLUETOOTH_CONNECT =
            "android.permission.BLUETOOTH_CONNECT";

    /** Android 6.0 Marshmallow API level where runtime location scan checks began. */
    public static final int API_ANDROID_6_MARSHMALLOW = 23;

    /** Android 12 (S) API level introducing BLUETOOTH_SCAN, BLUETOOTH_CONNECT, and FLAG_MUTABLE. */
    public static final int API_ANDROID_12_S = 31;

    /** Android 13 (Tiramisu) API level introducing dynamic receiver export flags. */
    public static final int API_ANDROID_13_TIRAMISU = 33;

    private static final int PENDING_INTENT_FLAG_MUTABLE = 0x02000000;
    private static final int RECEIVER_EXPORTED_FLAG = 0x00000002;
    private static final int RECEIVER_NOT_EXPORTED_FLAG = 0x00000004;

    private static final List<String> PERMS_NONE = Collections.emptyList();
    private static final List<String> PERMS_LEGACY_BT_CONNECT =
            Collections.singletonList(PERMISSION_BLUETOOTH);
    private static final List<String> PERMS_LEGACY_BT_ADMIN =
            Collections.singletonList(PERMISSION_BLUETOOTH_ADMIN);
    private static final List<String> PERMS_LEGACY_PRE23_SCAN = Collections.unmodifiableList(
            Arrays.asList(PERMISSION_BLUETOOTH, PERMISSION_BLUETOOTH_ADMIN));
    private static final List<String> PERMS_LEGACY_API23_SCAN = Collections.unmodifiableList(
            Arrays.asList(
                    PERMISSION_BLUETOOTH,
                    PERMISSION_BLUETOOTH_ADMIN,
                    PERMISSION_ACCESS_FINE_LOCATION));
    private static final List<String> PERMS_API31_SCAN =
            Collections.singletonList(PERMISSION_BLUETOOTH_SCAN);
    private static final List<String> PERMS_API31_CONNECT =
            Collections.singletonList(PERMISSION_BLUETOOTH_CONNECT);
    private static final List<String> PERMS_API31_SCAN_AND_CONNECT = Collections.unmodifiableList(
            Arrays.asList(PERMISSION_BLUETOOTH_SCAN, PERMISSION_BLUETOOTH_CONNECT));

    private static final AtomicReference<Context> APPLICATION_CONTEXT = new AtomicReference<>();
    private static final AtomicReference<WeakReference<Activity>> CURRENT_ACTIVITY =
            new AtomicReference<>();
    private static volatile Integer sdkIntOverrideForTesting;

    private ALLBlueAndroidHost() {}

    /** Transport operations guarded by Android runtime or manifest permissions. */
    public enum PermissionOperation {
        BLE_SCAN,
        BLE_CONNECT,
        BLE_SCAN_AND_CONNECT,
        CLASSIC_BONDED,
        CLASSIC_CONNECT,
        CLASSIC_DISCOVER,
        CLASSIC_CANCEL_DISCOVERY,
        USB_HOST
    }

    /** Strategy interface for evaluating whether a permission name is currently granted. */
    @FunctionalInterface
    public interface PermissionChecker {
        boolean isPermissionGranted(String permission);
    }

    /**
     * Immutable structured result of an Android permission preflight check.
     *
     * <p>Exposes both Java collections and primitive/array getters so JNI bridges
     * can inspect outcomes and format {@code ALLBLUE_ERR_PERMISSION} diagnostics
     * without catching Java exceptions.
     */
    public static final class PermissionPreflightResult {
        private final PermissionOperation operation;
        private final int sdkInt;
        private final boolean hostInitialized;
        private final boolean granted;
        private final List<String> requiredPermissions;
        private final List<String> missingPermissions;
        private final String diagnosticMessage;

        PermissionPreflightResult(
                PermissionOperation operation,
                int sdkInt,
                boolean hostInitialized,
                List<String> requiredPermissions,
                List<String> missingPermissions,
                String diagnosticMessage) {
            this.operation = operation;
            this.sdkInt = sdkInt;
            this.hostInitialized = hostInitialized;
            this.requiredPermissions = unmodifiableCopy(requiredPermissions);
            this.missingPermissions = unmodifiableCopy(missingPermissions);
            this.granted = hostInitialized
                    && operation != null
                    && this.missingPermissions.isEmpty()
                    && (diagnosticMessage == null || diagnosticMessage.isEmpty());
            this.diagnosticMessage = this.granted
                    ? ""
                    : (diagnosticMessage != null ? diagnosticMessage : "Permission denied");
        }

        public boolean isGranted() {
            return granted;
        }

        public boolean isHostInitialized() {
            return hostInitialized;
        }

        public PermissionOperation getOperation() {
            return operation;
        }

        public String getOperationName() {
            return operation != null ? operation.name() : "UNKNOWN";
        }

        public int getSdkInt() {
            return sdkInt;
        }

        public List<String> getRequiredPermissions() {
            return requiredPermissions;
        }

        public List<String> getMissingPermissions() {
            return missingPermissions;
        }

        public String[] getRequiredPermissionsArray() {
            return requiredPermissions.toArray(new String[0]);
        }

        public String[] getMissingPermissionsArray() {
            return missingPermissions.toArray(new String[0]);
        }

        public String getDiagnosticMessage() {
            return diagnosticMessage;
        }

        private static List<String> unmodifiableCopy(List<String> items) {
            return (items == null || items.isEmpty())
                    ? Collections.emptyList()
                    : Collections.unmodifiableList(new ArrayList<>(items));
        }

        @Override
        public boolean equals(Object obj) {
            if (this == obj) {
                return true;
            }
            if (!(obj instanceof PermissionPreflightResult)) {
                return false;
            }
            PermissionPreflightResult other = (PermissionPreflightResult) obj;
            return sdkInt == other.sdkInt
                    && hostInitialized == other.hostInitialized
                    && granted == other.granted
                    && operation == other.operation
                    && requiredPermissions.equals(other.requiredPermissions)
                    && missingPermissions.equals(other.missingPermissions)
                    && diagnosticMessage.equals(other.diagnosticMessage);
        }

        @Override
        public int hashCode() {
            return Objects.hash(
                    operation,
                    sdkInt,
                    hostInitialized,
                    granted,
                    requiredPermissions,
                    missingPermissions,
                    diagnosticMessage);
        }

        @Override
        public String toString() {
            return "PermissionPreflightResult{operation=" + getOperationName()
                    + ", sdkInt=" + sdkInt
                    + ", hostInitialized=" + hostInitialized
                    + ", granted=" + granted
                    + ", requiredPermissions=" + requiredPermissions
                    + ", missingPermissions=" + missingPermissions
                    + ", diagnosticMessage='" + diagnosticMessage + "'}";
        }
    }

    /**
     * Registers the Android application {@link Context} for ALLBlue native bridges,
     * extracting {@link Context#getApplicationContext()} to prevent Activity leaks.
     */
    public static void initialize(Context context) {
        Objects.requireNonNull(context, "context must not be null");
        Context appContext = context.getApplicationContext();
        if (appContext == null) {
            if (context instanceof Application) {
                appContext = context;
            } else {
                throw new IllegalArgumentException(
                        "context.getApplicationContext() returned null; pass a valid Android Context");
            }
        }
        APPLICATION_CONTEXT.set(appContext);
    }

    /** Returns {@code true} once {@link #initialize(Context)} has stored an application context. */
    public static boolean isInitialized() {
        return APPLICATION_CONTEXT.get() != null;
    }

    /** Returns the registered application {@link Context}, or {@code null} if not initialized. */
    public static Context getContextOrNull() {
        return APPLICATION_CONTEXT.get();
    }

    /** Returns the registered application {@link Context}, or throws if uninitialized. */
    public static Context requireContext() {
        Context context = APPLICATION_CONTEXT.get();
        if (context == null) {
            throw new IllegalStateException(
                    "ALLBlueAndroidHost is not initialized; call ALLBlueAndroidHost.initialize(context) first");
        }
        return context;
    }

    /** Weakly records or clears the current foreground {@link Activity} without retaining it. */
    public static void setCurrentActivity(Activity activity) {
        WeakReference<Activity> ref = CURRENT_ACTIVITY.getAndSet(activity != null ? new WeakReference<>(activity) : null);
        Activity previous = ref == null ? null : ref.get();
        if (previous != null && previous != activity) ALLBlueBluetoothAccess.detach(previous);
    }

    /** Returns the weakly held foreground {@link Activity}, or {@code null} if unavailable. */
    public static Activity getCurrentActivityOrNull() {
        WeakReference<Activity> ref = CURRENT_ACTIVITY.get();
        return ref != null ? ref.get() : null;
    }

    /** Clears registered host state and test overrides. Intended for unit tests only. */
    public static void resetForTesting() {
        APPLICATION_CONTEXT.set(null);
        CURRENT_ACTIVITY.set(null);
        sdkIntOverrideForTesting = null;
    }

    static void setSdkIntForTesting(Integer sdkInt) {
        sdkIntOverrideForTesting = sdkInt;
    }

    /** Returns the effective Android API level ({@link Build.VERSION#SDK_INT} or test override). */
    public static int currentSdkInt() {
        Integer override = sdkIntOverrideForTesting;
        return override != null ? override : Build.VERSION.SDK_INT;
    }

    /** Resolves the system {@link BluetoothManager}, or {@code null} if unsupported. */
    public static BluetoothManager getBluetoothManager() {
        Object service = requireContext().getSystemService(Context.BLUETOOTH_SERVICE);
        return (service instanceof BluetoothManager) ? (BluetoothManager) service : null;
    }

    /** Resolves the default {@link BluetoothAdapter}, or {@code null} if unavailable. */
    public static BluetoothAdapter getBluetoothAdapter() {
        BluetoothManager manager = getBluetoothManager();
        return manager != null ? manager.getAdapter() : null;
    }

    /** Resolves the system {@link UsbManager}, or {@code null} if USB Host is unsupported. */
    public static UsbManager getUsbManager() {
        Object service = requireContext().getSystemService(Context.USB_SERVICE);
        return (service instanceof UsbManager) ? (UsbManager) service : null;
    }

    /** Creates an explicit package-scoped {@link Intent} for Android 12-15+ mutable broadcasts. */
    public static Intent createExplicitPackageIntent(String action) {
        Objects.requireNonNull(action, "action must not be null");
        Context context = requireContext();
        Intent intent = new Intent(action);
        intent.setPackage(context.getPackageName());
        return intent;
    }

    /** Adds {@link PendingIntent#FLAG_MUTABLE} when running on Android 12+ (API 31+). */
    public static int mutablePendingIntentFlags(int baseFlags) {
        return currentSdkInt() >= API_ANDROID_12_S
                ? (baseFlags | PENDING_INTENT_FLAG_MUTABLE)
                : baseFlags;
    }

    /**
     * Registers a receiver for protected broadcasts from privileged apps such as Bluetooth.
     * These broadcasts require an exported receiver on Android 13+ (API 33+).
     */
    @SuppressWarnings("UnspecifiedRegisterReceiverFlag")
    public static Intent registerExportedReceiver(
            BroadcastReceiver receiver, IntentFilter filter) {
        Objects.requireNonNull(receiver, "receiver must not be null");
        Objects.requireNonNull(filter, "filter must not be null");
        Context context = requireContext();
        if (currentSdkInt() >= API_ANDROID_13_TIRAMISU) {
            return context.registerReceiver(receiver, filter, RECEIVER_EXPORTED_FLAG);
        }
        return context.registerReceiver(receiver, filter);
    }

    /** Registers a dynamic {@link BroadcastReceiver} as non-exported on Android 13+ (API 33+). */
    @SuppressWarnings("UnspecifiedRegisterReceiverFlag")
    public static Intent registerUnexportedReceiver(
            BroadcastReceiver receiver, IntentFilter filter) {
        Objects.requireNonNull(receiver, "receiver must not be null");
        Objects.requireNonNull(filter, "filter must not be null");
        Context context = requireContext();
        if (currentSdkInt() >= API_ANDROID_13_TIRAMISU) {
            return context.registerReceiver(receiver, filter, RECEIVER_NOT_EXPORTED_FLAG);
        }
        return context.registerReceiver(receiver, filter);
    }

    /** Returns the immutable list of Android permissions required for {@code operation}. */
    public static List<String> requiredPermissions(PermissionOperation operation, int sdkInt) {
        Objects.requireNonNull(operation, "operation must not be null");
        if (sdkInt >= API_ANDROID_12_S) {
            switch (operation) {
                case BLE_SCAN:
                case CLASSIC_CANCEL_DISCOVERY:
                    return PERMS_API31_SCAN;
                case BLE_CONNECT:
                case CLASSIC_BONDED:
                case CLASSIC_CONNECT:
                    return PERMS_API31_CONNECT;
                case BLE_SCAN_AND_CONNECT:
                case CLASSIC_DISCOVER:
                    return PERMS_API31_SCAN_AND_CONNECT;
                case USB_HOST:
                    return PERMS_NONE;
            }
        } else {
            switch (operation) {
                case BLE_SCAN:
                case BLE_SCAN_AND_CONNECT:
                case CLASSIC_DISCOVER:
                    return sdkInt >= API_ANDROID_6_MARSHMALLOW
                            ? PERMS_LEGACY_API23_SCAN
                            : PERMS_LEGACY_PRE23_SCAN;
                case BLE_CONNECT:
                case CLASSIC_BONDED:
                case CLASSIC_CONNECT:
                    return PERMS_LEGACY_BT_CONNECT;
                case CLASSIC_CANCEL_DISCOVERY:
                    return PERMS_LEGACY_BT_ADMIN;
                case USB_HOST:
                    return PERMS_NONE;
            }
        }
        return PERMS_NONE;
    }

    /** Runs permission preflight against the registered host context without throwing. */
    public static PermissionPreflightResult preflight(PermissionOperation operation) {
        return preflight(APPLICATION_CONTEXT.get(), operation);
    }

    /** Runs permission preflight against an explicit {@link Context} without throwing. */
    public static PermissionPreflightResult preflight(
            Context context, PermissionOperation operation) {
        int sdkInt = currentSdkInt();
        if (operation == null) {
            return new PermissionPreflightResult(
                    null, sdkInt, context != null, PERMS_NONE, PERMS_NONE,
                    "PermissionOperation must not be null");
        }
        List<String> required = requiredPermissions(operation, sdkInt);
        if (context == null) {
            return new PermissionPreflightResult(
                    operation, sdkInt, false, required, required,
                    "ALLBlueAndroidHost is not initialized; call ALLBlueAndroidHost.initialize(context) before opening Android transports");
        }
        return evaluatePermissions(
                operation, sdkInt, required, perm -> checkContextPermission(context, perm));
    }

    /** Runs permission preflight using an explicit API level and {@link PermissionChecker}. */
    public static PermissionPreflightResult preflight(
            PermissionOperation operation, int sdkInt, PermissionChecker checker) {
        if (operation == null) {
            return new PermissionPreflightResult(
                    null, sdkInt, true, PERMS_NONE, PERMS_NONE,
                    "PermissionOperation must not be null");
        }
        List<String> required = requiredPermissions(operation, sdkInt);
        if (checker == null) {
            return new PermissionPreflightResult(
                    operation, sdkInt, false, required, required,
                    "PermissionChecker must not be null");
        }
        return evaluatePermissions(operation, sdkInt, required, checker);
    }

    public static PermissionPreflightResult preflightBleScan() {
        return preflight(PermissionOperation.BLE_SCAN);
    }

    public static PermissionPreflightResult preflightBleConnect() {
        return preflight(PermissionOperation.BLE_CONNECT);
    }

    public static PermissionPreflightResult preflightBleScanAndConnect() {
        return preflight(PermissionOperation.BLE_SCAN_AND_CONNECT);
    }

    public static PermissionPreflightResult preflightClassicBonded() {
        return preflight(PermissionOperation.CLASSIC_BONDED);
    }

    public static PermissionPreflightResult preflightClassicConnect() {
        return preflight(PermissionOperation.CLASSIC_CONNECT);
    }

    public static PermissionPreflightResult preflightClassicDiscover() {
        return preflight(PermissionOperation.CLASSIC_DISCOVER);
    }

    public static PermissionPreflightResult preflightClassicCancelDiscovery() {
        return preflight(PermissionOperation.CLASSIC_CANCEL_DISCOVERY);
    }

    public static PermissionPreflightResult preflightUsbHost() {
        return preflight(PermissionOperation.USB_HOST);
    }

    private static PermissionPreflightResult evaluatePermissions(
            PermissionOperation operation,
            int sdkInt,
            List<String> required,
            PermissionChecker checker) {
        if (required.isEmpty()) {
            return new PermissionPreflightResult(
                    operation, sdkInt, true, PERMS_NONE, PERMS_NONE, "");
        }
        List<String> missing = new ArrayList<>(required.size());
        String checkFailureDetail = null;
        for (String permission : required) {
            try {
                if (!checker.isPermissionGranted(permission)) {
                    missing.add(permission);
                }
            } catch (RuntimeException ex) {
                missing.add(permission);
                if (checkFailureDetail == null) {
                    checkFailureDetail = ex.getClass().getSimpleName()
                            + (ex.getMessage() != null ? ": " + ex.getMessage() : "");
                }
            }
        }
        if (missing.isEmpty()) {
            return new PermissionPreflightResult(
                    operation, sdkInt, true, required, PERMS_NONE, "");
        }
        StringBuilder message = new StringBuilder("Missing Android runtime permission");
        if (missing.size() > 1) {
            message.append('s');
        }
        message.append(" for ")
                .append(operation.name())
                .append(" (SDK ")
                .append(sdkInt)
                .append("): ")
                .append(String.join(", ", missing));
        if (checkFailureDetail != null) {
            message.append(" (check failed with ").append(checkFailureDetail).append(')');
        }
        return new PermissionPreflightResult(
                operation, sdkInt, true, required, missing, message.toString());
    }

    private static boolean checkContextPermission(Context context, String permission) {
        return context.checkPermission(permission, safeMyPid(), safeMyUid())
                == PackageManager.PERMISSION_GRANTED;
    }

    private static int safeMyPid() {
        try {
            return Process.myPid();
        } catch (RuntimeException ignored) {
            return 0;
        }
    }

    private static int safeMyUid() {
        try {
            return Process.myUid();
        } catch (RuntimeException ignored) {
            return 0;
        }
    }
}
