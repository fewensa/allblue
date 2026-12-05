package io.allblue.android;

import android.app.Activity;
import android.content.Context;
import android.hardware.usb.UsbDevice;
import io.allblue.android.ALLBlueAndroidHost.PermissionOperation;
import io.allblue.android.ALLBlueAndroidHost.PermissionPreflightResult;
import io.allblue.core.ALLBlueChannel;
import io.allblue.core.AccessRequest;
import io.allblue.core.AccessResult;
import io.allblue.core.AccessStatus;
import io.allblue.core.ALLBlueDevice;
import io.allblue.core.ALLBlueException;
import io.allblue.core.Transport;
import io.allblue.core.WatchSubscription;
import io.allblue.core.endpoint.CustomEndpoint;
import io.allblue.core.endpoint.Endpoint;
import io.allblue.jni.CoreNative;
import java.util.List;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Consumer;
import java.util.function.Predicate;

/**
 * Android SDK entrypoint integrating {@link ALLBlueAndroidHost} and the Android BLE,
 * Bluetooth Classic, and USB Host transport bridges with the unified {@link ALLBlueChannel} API.
 *
 * <p>Stores only {@link Context#getApplicationContext()} so calling {@link #init(Context)} from
 * an {@link Activity} never retains or leaks Activity instances.
 */
public final class ALLBlueAndroid {

    private static final ExecutorService IO =
            Executors.newCachedThreadPool(
                    job -> {
                        Thread thread = new Thread(job, "allblue-android-io");
                        thread.setDaemon(true);
                        return thread;
                    });

    private static final AtomicBoolean BRIDGES_REGISTERED = new AtomicBoolean(false);
    private static final AtomicBoolean BLE_NATIVE_REGISTERED = new AtomicBoolean(false);
    private static final AtomicBoolean CLASSIC_NATIVE_REGISTERED = new AtomicBoolean(false);

    private ALLBlueAndroid() {}

    /**
     * Initializes the Android host context and registers the BLE, Classic, and USB bridges.
     * Safe to invoke multiple times; stores {@code context.getApplicationContext()} only.
     */
    public static void init(Context context) {
        Objects.requireNonNull(context, "context must not be null");
        Context appContext = context.getApplicationContext();
        ALLBlueAndroidHost.initialize(appContext != null ? appContext : context);
        registerBridges();
    }

    /** Alias for {@link #init(Context)} matching {@link ALLBlueAndroidHost#initialize(Context)}. */
    public static void initialize(Context context) {
        init(context);
    }

    /** Returns {@code true} after {@link #init(Context)} has initialized the Android host. */
    public static boolean isInitialized() {
        return ALLBlueAndroidHost.isInitialized() && BRIDGES_REGISTERED.get();
    }

    /** Returns the stored {@link Context#getApplicationContext()}, or {@code null} if uninitialized. */
    public static Context getApplicationContext() {
        return ALLBlueAndroidHost.getContextOrNull();
    }

    /** Weakly tracks the foreground {@link Activity} without creating strong references. */
    public static void setCurrentActivity(Activity activity) {
        ALLBlueAndroidHost.setCurrentActivity(activity);
    }

    /** Returns the weakly held foreground {@link Activity}, or {@code null}. */
    public static Activity getCurrentActivityOrNull() {
        return ALLBlueAndroidHost.getCurrentActivityOrNull();
    }

    /** Returns whether the Android BLE, Classic, and USB bridge classes have been registered. */
    public static boolean areBridgesRegistered() {
        return BRIDGES_REGISTERED.get();
    }

    /** Runs a structured Android runtime permission preflight check without throwing. */
    public static PermissionPreflightResult preflight(PermissionOperation operation) {
        return ALLBlueAndroidHost.preflight(operation);
    }

    /**
     * Verifies Android runtime permissions for {@code operation}, throwing
     * {@link ALLBlueException.Permission} ({@code code == -3}) when denied or uninitialized.
     */
    public static void requirePermission(PermissionOperation operation) {
        PermissionPreflightResult result = ALLBlueAndroidHost.preflight(operation);
        if (!result.isGranted()) {
            throw new ALLBlueException.Permission(result.getDiagnosticMessage());
        }
    }

    /** Concrete transports available in the loaded native library. */
    public static java.util.Set<Transport> supportedTransports() {
        return io.allblue.java.ALLBlue.supportedTransports();
    }

    public static boolean supportsTransport(Transport transport) {
        return io.allblue.java.ALLBlue.supportsTransport(transport);
    }

    /** Reads the shared Android host prerequisites without triggering consent. */
    public static AccessResult accessStatus(AccessRequest request) {
        if (!accessHostReady(request)) return new AccessResult(AccessStatus.MISSING_CONFIGURATION, null);
        return io.allblue.java.ALLBlue.accessStatus(request);
    }

    /** Requests access through the registered Android host. */
    public static AccessResult requestAccess(AccessRequest request) {
        if (!accessHostReady(request)) return new AccessResult(AccessStatus.MISSING_CONFIGURATION, null);
        return io.allblue.java.ALLBlue.requestAccess(request);
    }

    public static CompletableFuture<AccessResult> accessStatusAsync(AccessRequest request) {
        if (!accessHostReady(request))
            return CompletableFuture.completedFuture(new AccessResult(AccessStatus.MISSING_CONFIGURATION, null));
        return io.allblue.java.ALLBlue.accessStatusAsync(request);
    }

    public static CompletableFuture<AccessResult> requestAccessAsync(AccessRequest request) {
        if (!accessHostReady(request))
            return CompletableFuture.completedFuture(new AccessResult(AccessStatus.MISSING_CONFIGURATION, null));
        return io.allblue.java.ALLBlue.requestAccessAsync(request);
    }

    private static boolean accessHostReady(AccessRequest request) {
        return Objects.requireNonNull(request).endpoint() instanceof CustomEndpoint || isInitialized();
    }

    /** Opens a unified {@link ALLBlueChannel} after validating Android host and permissions. */
    public static ALLBlueChannel open(Endpoint endpoint) {
        Objects.requireNonNull(endpoint, "endpoint must not be null");
        if (endpoint instanceof CustomEndpoint) return io.allblue.java.ALLBlue.open(endpoint);
        requireInitialized();
        preflightOpen(endpoint.transport());
        return io.allblue.java.ALLBlue.open(endpoint);
    }

    /** Asynchronously opens a unified {@link ALLBlueChannel} on the Android I/O pool. */
    public static CompletableFuture<ALLBlueChannel> openAsync(Endpoint endpoint) {
        return CompletableFuture.supplyAsync(() -> open(endpoint), IO);
    }

    public static ALLBlueChannel open(Endpoint endpoint, io.allblue.core.OpenRetry retry) {
        return open(endpoint, false, retry);
    }
    public static ALLBlueChannel open(Endpoint endpoint, boolean interactive, io.allblue.core.OpenRetry retry) {
        if (!(endpoint instanceof CustomEndpoint)) requireInitialized();
        return io.allblue.java.ALLBlue.open(endpoint, interactive, retry);
    }
    public static CompletableFuture<ALLBlueChannel> openAsync(Endpoint endpoint, io.allblue.core.OpenRetry retry) {
        return openAsync(endpoint, false, retry);
    }
    public static CompletableFuture<ALLBlueChannel> openAsync(
            Endpoint endpoint, boolean interactive, io.allblue.core.OpenRetry retry) {
        if (!(endpoint instanceof CustomEndpoint)) requireInitialized();
        return io.allblue.java.ALLBlue.openAsync(endpoint, interactive, retry);
    }

    /** Returns a snapshot of available devices across all transports. */
    public static List<ALLBlueDevice> devices() {
        return devices(Transport.ALL, null);
    }

    /** Returns a snapshot of available devices for {@code transport}. */
    public static List<ALLBlueDevice> devices(Transport transport) {
        return devices(transport, null);
    }

    /** Returns a filtered snapshot of available devices for {@code transport}. */
    public static List<ALLBlueDevice> devices(
            Transport transport, Predicate<ALLBlueDevice> filter) {
        Objects.requireNonNull(transport, "transport must not be null");
        requireInitialized();
        preflightSnapshot(transport);
        return io.allblue.java.ALLBlue.devices(transport, filter);
    }

    /** Asynchronously returns a snapshot of available devices across all transports. */
    public static CompletableFuture<List<ALLBlueDevice>> devicesAsync() {
        return devicesAsync(Transport.ALL, null);
    }

    /** Asynchronously returns a snapshot of available devices for {@code transport}. */
    public static CompletableFuture<List<ALLBlueDevice>> devicesAsync(Transport transport) {
        return devicesAsync(transport, null);
    }

    /** Asynchronously returns a filtered snapshot of available devices for {@code transport}. */
    public static CompletableFuture<List<ALLBlueDevice>> devicesAsync(
            Transport transport, Predicate<ALLBlueDevice> filter) {
        return CompletableFuture.supplyAsync(() -> devices(transport, filter), IO);
    }

    public static boolean isDiscovering(Transport transport) {
        requireInitialized();
        return io.allblue.java.ALLBlue.isDiscovering(transport);
    }

    public static WatchSubscription watchDiscoveryState(Transport transport, Consumer<Boolean> listener) {
        requireInitialized();
        return io.allblue.java.ALLBlue.watchDiscoveryState(transport, listener);
    }

    public static WatchSubscription discover(io.allblue.core.NetDiscoveryOptions options, Consumer<ALLBlueDevice> listener) {
        requireInitialized();
        return io.allblue.java.ALLBlue.discover(options, listener);
    }

    public static java.util.List<io.allblue.core.NetInterface> networkInterfaces() {
        requireInitialized();
        return io.allblue.java.ALLBlueNet.interfaces();
    }

    public static WatchSubscription discover(io.allblue.core.NetDiscoveryOptions options, Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        return discover(options, false, filter, listener, onComplete, onError);
    }

    public static WatchSubscription discover(io.allblue.core.NetDiscoveryOptions options, boolean interactive,
            Predicate<ALLBlueDevice> filter, Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        requireInitialized();
        return io.allblue.java.ALLBlue.discover(options, interactive, filter, listener, onComplete, onError);
    }

    public static WatchSubscription discover(io.allblue.core.ClassicDiscoveryOptions options,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        requireInitialized();
        preflightDiscover(Transport.CLASSIC);
        return io.allblue.java.ALLBlue.discover(options, listener, onComplete, onError);
    }

    /** Starts live device discovery across all transports. */
    public static WatchSubscription discover(Consumer<ALLBlueDevice> listener) {
        return discover(Transport.ALL, null, listener);
    }

    /** Starts live device discovery for {@code transport}. */
    public static WatchSubscription discover(
            Transport transport, Consumer<ALLBlueDevice> listener) {
        return discover(transport, null, listener);
    }

    /** Starts filtered live device discovery for {@code transport}. */
    public static WatchSubscription discover(
            Transport transport,
            Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener) {
        Objects.requireNonNull(transport, "transport must not be null");
        Objects.requireNonNull(listener, "listener must not be null");
        requireInitialized();
        preflightDiscover(transport);
        return io.allblue.java.ALLBlue.discover(transport, filter, listener);
    }

    public static WatchSubscription discover(
            Transport transport, boolean interactive, Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        requireInitialized();
        if (!interactive) preflightDiscover(transport);
        return io.allblue.java.ALLBlue.discover(transport, interactive, filter, listener, onComplete, onError);
    }

    public static List<io.allblue.core.WifiAccessPoint> scanAccessPoints(java.time.Duration timeout) {
        requireInitialized();
        return io.allblue.java.WifiHotspot.scanAccessPoints(timeout);
    }

    public static java.util.Optional<io.allblue.core.WifiHotspotInfo> currentNetwork() {
        requireInitialized();
        return io.allblue.java.WifiHotspot.currentNetwork();
    }

    /** The caller can signal cancellation from another thread while association is pending. */
    public static io.allblue.core.WifiHotspotSession connectHotspot(io.allblue.core.WifiHotspotConfig config,
            android.os.CancellationSignal cancellation) {
        requireInitialized();
        if (cancellation == null) return io.allblue.java.WifiHotspot.connect(config);
        if (cancellation.isCanceled()) throw new ALLBlueException.Cancelled("Wi-Fi join cancelled");
        try (io.allblue.java.WifiHotspot.Cancellation token = new io.allblue.java.WifiHotspot.Cancellation()) {
            cancellation.setOnCancelListener(token::cancelConnect);
            try { return io.allblue.java.WifiHotspot.connect(config, token); }
            finally { cancellation.setOnCancelListener(null); }
        }
    }

    /** Enumerates attached Android USB Host devices via {@link ALLBlueUsbBridge}. */
    public static List<ALLBlueUsbBridge.DeviceInfo> usbDevices() {
        requireInitialized();
        return ALLBlueUsbBridge.devices();
    }

    /**
     * Requests Android USB Host permission on a worker thread and throws the matching
     * {@link ALLBlueException} subclass if permission is denied, timed out, or unsupported.
     */
    public static void requestUsbPermission(UsbDevice device, long timeoutMillis) {
        requireInitialized();
        int status = ALLBlueUsbBridge.requestPermission(device, timeoutMillis);
        if (status != 0) {
            throw ALLBlueException.fromStatus(status, "USB permission request failed (" + status + ")");
        }
    }

    /**
     * Opens a borrowed Android USB file descriptor via {@link ALLBlueUsbBridge}, throwing
     * {@link ALLBlueException} on permission or I/O failure.
     */
    public static int openUsbDeviceFd(UsbDevice device) {
        requireInitialized();
        int fdOrErr = ALLBlueUsbBridge.openDeviceFd(device);
        if (fdOrErr < 0) {
            throw ALLBlueException.fromStatus(fdOrErr, "Failed to open Android USB FD (" + fdOrErr + ")");
        }
        return fdOrErr;
    }

    /** Releases a USB connection previously opened with {@link #openUsbDeviceFd(UsbDevice)}. */
    public static void closeUsbConnection(int fd) {
        ALLBlueUsbBridge.closeConnection(fd);
    }

    static void resetForTesting() {
        BRIDGES_REGISTERED.set(false);
        BLE_NATIVE_REGISTERED.set(false);
        CLASSIC_NATIVE_REGISTERED.set(false);
        ALLBlueBleBridge.resetForTesting();
        ALLBlueClassicBridge.resetForTesting();
        ALLBlueAndroidHost.resetForTesting();
    }

    private static void registerBridges() {
        // Loading from the application's class loader lets JNI_OnLoad register the network
        // and hotspot methods even when the first operation runs on a native worker thread.
        if ("Dalvik".equals(System.getProperty("java.vm.name"))) System.loadLibrary("allblue");
        // JNI_OnLoad resolves ALLBlueNetBridge and ALLBlueWifiHotspotBridge from this class loader.
        BRIDGES_REGISTERED.set(true);
        if (BLE_NATIVE_REGISTERED.compareAndSet(false, true)) {
            try {
                ALLBlueBleBridge.nativeInit();
            } catch (UnsatisfiedLinkError ignored) {
                // Desktop host liballblue.so (Robolectric JVM tests) omits Android-only JNI hooks.
                BLE_NATIVE_REGISTERED.set(false);
            }
        }
        if (CLASSIC_NATIVE_REGISTERED.compareAndSet(false, true)) {
            try {
                ALLBlueClassicBridge.nativeInit();
            } catch (UnsatisfiedLinkError ignored) {
                CLASSIC_NATIVE_REGISTERED.set(false);
            }
        }
    }

    private static void requireInitialized() {
        if (!ALLBlueAndroidHost.isInitialized()) {
            throw new ALLBlueException.Permission(
                    "ALLBlueAndroid is not initialized; call ALLBlueAndroid.init(context) first");
        }
    }

    private static boolean shouldPreflight(Transport transport) {
        if (transport == Transport.ALL || transport == Transport.NET) return false;
        try {
            int mask = CoreNative.supportedTransports();
            return mask < 0 || (mask & (1 << transport.code())) != 0;
        } catch (LinkageError legacyBridge) {
            return true;
        }
    }

    private static void preflightOpen(Transport transport) {
        // Android USB serial opens can target a supplied host device or descriptor.
        if (transport != Transport.SERIAL && !shouldPreflight(transport)) return;
        switch (transport) {
            case BLE:
                requirePermission(PermissionOperation.BLE_CONNECT);
                break;
            case CLASSIC:
                requirePermission(PermissionOperation.CLASSIC_CONNECT);
                break;
            case USB:
            case SERIAL:
                requirePermission(PermissionOperation.USB_HOST);
                break;
            default:
                break;
        }
    }

    private static void preflightSnapshot(Transport transport) {
        if (!shouldPreflight(transport)) return;
        switch (transport) {
            case BLE:
                requirePermission(PermissionOperation.BLE_CONNECT);
                break;
            case CLASSIC:
                requirePermission(PermissionOperation.CLASSIC_BONDED);
                break;
            case USB:
            case SERIAL:
                requirePermission(PermissionOperation.USB_HOST);
                break;
            default:
                break;
        }
    }

    private static void preflightDiscover(Transport transport) {
        if (!shouldPreflight(transport)) return;
        switch (transport) {
            case BLE:
                requirePermission(PermissionOperation.BLE_SCAN);
                break;
            case CLASSIC:
                requirePermission(PermissionOperation.CLASSIC_DISCOVER);
                break;
            case USB:
            case SERIAL:
                requirePermission(PermissionOperation.USB_HOST);
                break;
            default:
                break;
        }
    }
}
