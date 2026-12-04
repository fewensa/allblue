package io.allblue.android;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import io.allblue.android.ALLBlueAndroidHost.PermissionPreflightResult;
import io.allblue.android.ClassicRfcommTransport.AdapterHandle;
import io.allblue.android.ClassicRfcommTransport.AdapterProvider;
import io.allblue.android.ClassicRfcommTransport.DeviceRecord;
import io.allblue.android.ClassicRfcommTransport.RemoteDeviceHandle;
import io.allblue.android.ClassicRfcommTransport.SocketHandle;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Android Bluetooth Classic (BR/EDR) bridge exposing bonded snapshots, live inquiry
 * discovery, and RFCOMM SPP sockets with dedicated background RX loops to Rust JNI.
 */
public final class ALLBlueClassicBridge {

    /** Standard Bluetooth Serial Port Profile (SPP) UUID. */
    public static final String SPP_STANDARD_UUID_STRING = "00001101-0000-1000-8000-00805F9B34FB";

    static final UUID SPP_STANDARD_UUID = UUID.fromString(SPP_STANDARD_UUID_STRING);
    static final int RX_BUFFER_SIZE = 4096;
    static final String RX_THREAD_NAME = "allblue-rfcomm-rx";

    static final int ERR_INVALID_ARG = -1;
    static final int ERR_NOT_FOUND = -2;
    static final int ERR_PERMISSION = -3;
    static final int ERR_TIMEOUT = -4;
    static final int ERR_DISCONNECTED = -5;
    static final int ERR_UNSUPPORTED = -7;
    static final int ERR_IO = -9;
    static final int ERR_INTERNAL = -10;

    private static final ConcurrentHashMap<Long, ActiveDiscovery> ACTIVE_DISCOVERIES =
            new ConcurrentHashMap<>();
    private static final ConcurrentHashMap<Long, ClassicSession> ACTIVE_SESSIONS =
            new ConcurrentHashMap<>();

    private static final ScheduledExecutorService TIMEOUT_EXECUTOR =
            Executors.newSingleThreadScheduledExecutor(
                    runnable -> {
                        Thread thread = new Thread(runnable, "allblue-rfcomm-timeout");
                        thread.setDaemon(true);
                        return thread;
                    });

    private static volatile NativeCallbacks nativeCallbacks = new JniNativeCallbacks();
    private static volatile AdapterProvider adapterProvider =
            ClassicRfcommTransport.defaultProvider();

    private ALLBlueClassicBridge() {}

    interface NativeCallbacks {
        void onClassicDeviceFound(
                long scanHandle,
                String address,
                String name,
                boolean bonded,
                boolean hasRssi,
                int rssi,
                String[] uuids);

        void onClassicDiscoveryFinished(long scanHandle);

        void onClassicData(long connHandle, byte[] data, int length);

        void onClassicDisconnected(long connHandle, int errorCode, String message);
    }

    private static final class ActiveDiscovery {
        final Context context;
        final AdapterHandle adapter;
        final BroadcastReceiver receiver;

        ActiveDiscovery(Context context, AdapterHandle adapter, BroadcastReceiver receiver) {
            this.context = context;
            this.adapter = adapter;
            this.receiver = receiver;
        }
    }

    private static final class ClassicSession {
        final long connHandle;
        final SocketHandle socket;
        final Object writeLock = new Object();
        final AtomicBoolean closed = new AtomicBoolean(false);
        final AtomicBoolean closedByLocal = new AtomicBoolean(false);
        final AtomicBoolean disconnectNotified = new AtomicBoolean(false);
        volatile OutputStream outputStream;

        ClassicSession(long connHandle, SocketHandle socket) {
            this.connHandle = connHandle;
            this.socket = socket;
        }

        boolean isClosed() {
            return closed.get();
        }

        void closeLocal() {
            closedByLocal.set(true);
            closeSocketOnce();
        }

        void closeSocketOnce() {
            if (closed.compareAndSet(false, true)) {
                safeCloseSocket(socket);
            }
        }

        void notifyDisconnectedOnce(int errorCode, String message) {
            if (disconnectNotified.compareAndSet(false, true)) {
                nativeCallbacks.onClassicDisconnected(
                        connHandle, errorCode, message != null ? message : "");
            }
        }
    }

    static void setCallbacksForTesting(NativeCallbacks callbacks) {
        nativeCallbacks = callbacks != null ? callbacks : new JniNativeCallbacks();
    }

    static void setAdapterProviderForTesting(AdapterProvider provider) {
        adapterProvider = provider != null ? provider : ClassicRfcommTransport.defaultProvider();
    }

    static void resetForTesting() {
        for (Long handle : new ArrayList<>(ACTIVE_DISCOVERIES.keySet())) {
            stopDiscovery(handle);
        }
        ACTIVE_DISCOVERIES.clear();
        for (Long handle : new ArrayList<>(ACTIVE_SESSIONS.keySet())) {
            closeConnection(handle);
        }
        ACTIVE_SESSIONS.clear();
        nativeCallbacks = new JniNativeCallbacks();
        adapterProvider = ClassicRfcommTransport.defaultProvider();
    }

    static String formatError(int errorCode, String message) {
        return errorCode + ":" + (message != null ? message : "Bluetooth Classic error");
    }

    /**
     * Returns bonded Classic/dual-mode devices. Element 0 is {@code ""} on success followed by
     * triples {@code (address, name, commaSeparatedUuids)}, or {@code "<errorCode>:<message>"}.
     */
    public static String[] getBondedDevices() {
        PermissionPreflightResult preflight = ALLBlueAndroidHost.preflightClassicBonded();
        if (!preflight.isGranted()) {
            return new String[] {formatError(ERR_PERMISSION, preflight.getDiagnosticMessage())};
        }
        try {
            AdapterHandle adapter = adapterProvider.getAdapter();
            if (adapter == null) {
                return new String[] {
                    formatError(ERR_UNSUPPORTED, "BluetoothAdapter is unavailable on this device")
                };
            }
            if (!adapter.isEnabled()) {
                return new String[] {formatError(ERR_IO, "Bluetooth adapter is disabled")};
            }
            List<DeviceRecord> bonded = adapter.getBondedDevices();
            if (bonded == null || bonded.isEmpty()) {
                return new String[] {""};
            }
            List<String> encoded = new ArrayList<>(1 + bonded.size() * 3);
            encoded.add("");
            for (DeviceRecord device : bonded) {
                if (device == null || device.address == null || device.address.isEmpty()
                        || device.deviceType == BluetoothDevice.DEVICE_TYPE_LE) {
                    continue;
                }
                encoded.add(device.address);
                encoded.add(device.name != null ? device.name : "");
                encoded.add(device.uuids.length == 0 ? "" : String.join(",", device.uuids));
            }
            return encoded.toArray(new String[0]);
        } catch (SecurityException ex) {
            return new String[] {formatError(ERR_PERMISSION, exceptionMessage(ex))};
        } catch (RuntimeException ex) {
            return new String[] {formatError(ERR_IO, exceptionMessage(ex))};
        }
    }

    /**
     * Starts live Classic inquiry discovery via a non-exported {@link BroadcastReceiver}.
     * Returns {@code null} on success or {@code "<errorCode>:<message>"} on error.
     */
    public static String startDiscovery(long nativeScanHandle) {
        PermissionPreflightResult preflight = ALLBlueAndroidHost.preflightClassicDiscover();
        if (!preflight.isGranted()) {
            return formatError(ERR_PERMISSION, preflight.getDiagnosticMessage());
        }
        Context context = ALLBlueAndroidHost.getContextOrNull();
        if (context == null) {
            return formatError(
                    ERR_PERMISSION,
                    "ALLBlueAndroidHost is not initialized; call ALLBlueAndroidHost.initialize(context) first");
        }
        try {
            AdapterHandle adapter = adapterProvider.getAdapter();
            if (adapter == null) {
                return formatError(ERR_UNSUPPORTED, "BluetoothAdapter is unavailable on this device");
            }
            if (!adapter.isEnabled()) {
                return formatError(ERR_IO, "Bluetooth adapter is disabled");
            }
            BroadcastReceiver receiver = createDiscoveryReceiver(nativeScanHandle);
            IntentFilter filter = new IntentFilter();
            filter.addAction(BluetoothDevice.ACTION_FOUND);
            filter.addAction(BluetoothDevice.ACTION_NAME_CHANGED);
            filter.addAction(BluetoothAdapter.ACTION_DISCOVERY_FINISHED);

            ActiveDiscovery active = new ActiveDiscovery(context, adapter, receiver);
            ActiveDiscovery previous = ACTIVE_DISCOVERIES.put(nativeScanHandle, active);
            if (previous != null) {
                cleanupDiscovery(previous);
            }
            ALLBlueAndroidHost.registerUnexportedReceiver(receiver, filter);
            if (!adapter.startDiscovery()) {
                ACTIVE_DISCOVERIES.remove(nativeScanHandle, active);
                safeUnregisterReceiver(context, receiver);
                return formatError(ERR_IO, "BluetoothAdapter.startDiscovery() returned false");
            }
            return null;
        } catch (SecurityException ex) {
            stopDiscovery(nativeScanHandle);
            return formatError(ERR_PERMISSION, exceptionMessage(ex));
        } catch (RuntimeException ex) {
            stopDiscovery(nativeScanHandle);
            return formatError(ERR_IO, exceptionMessage(ex));
        }
    }

    /** Unregisters the inquiry receiver and cancels active discovery. Strictly idempotent. */
    public static void stopDiscovery(long nativeScanHandle) {
        ActiveDiscovery active = ACTIVE_DISCOVERIES.remove(nativeScanHandle);
        if (active != null) {
            cleanupDiscovery(active);
        }
    }

    /**
     * Connects an RFCOMM SPP socket (cancelling inquiry discovery first) and launches a dedicated
     * daemon RX reader thread. Returns {@code null} on success or {@code "<errorCode>:<message>"}.
     */
    public static String connect(
            long nativeConnHandle,
            String address,
            String uuidString,
            boolean secure,
            long timeoutMs) {
        if (address == null || address.isEmpty() || timeoutMs <= 0) {
            return formatError(
                    ERR_INVALID_ARG, "Classic device address and positive timeout are required");
        }
        PermissionPreflightResult preflight = ALLBlueAndroidHost.preflightClassicConnect();
        if (!preflight.isGranted()) {
            return formatError(ERR_PERMISSION, preflight.getDiagnosticMessage());
        }
        UUID serviceUuid;
        try {
            serviceUuid =
                    (uuidString == null || uuidString.isEmpty())
                            ? SPP_STANDARD_UUID
                            : UUID.fromString(uuidString);
        } catch (IllegalArgumentException ex) {
            return formatError(ERR_INVALID_ARG, "Invalid SPP UUID: " + uuidString);
        }

        SocketHandle socket;
        try {
            AdapterHandle adapter = adapterProvider.getAdapter();
            if (adapter == null) {
                return formatError(ERR_UNSUPPORTED, "BluetoothAdapter is unavailable on this device");
            }
            if (!adapter.isEnabled()) {
                return formatError(ERR_IO, "Bluetooth adapter is disabled");
            }
            RemoteDeviceHandle device = adapter.getRemoteDevice(address);
            if (ALLBlueAndroidHost.preflightClassicCancelDiscovery().isGranted()) {
                safeCancelDiscovery(adapter);
            }
            socket =
                    secure
                            ? device.createRfcommSocketToServiceRecord(serviceUuid)
                            : device.createInsecureRfcommSocketToServiceRecord(serviceUuid);
        } catch (SecurityException ex) {
            return formatError(ERR_PERMISSION, exceptionMessage(ex));
        } catch (IllegalArgumentException ex) {
            return formatError(ERR_INVALID_ARG, exceptionMessage(ex));
        } catch (IOException | RuntimeException ex) {
            return formatError(ERR_IO, exceptionMessage(ex));
        }

        ClassicSession session = new ClassicSession(nativeConnHandle, socket);
        ClassicSession previous = ACTIVE_SESSIONS.put(nativeConnHandle, session);
        if (previous != null) {
            previous.closeLocal();
        }
        String connectError = connectWithTimeout(nativeConnHandle, session, socket, timeoutMs);
        if (connectError != null) {
            return connectError;
        }
        InputStream inputStream;
        OutputStream outputStream;
        try {
            inputStream = socket.getInputStream();
            outputStream = socket.getOutputStream();
        } catch (IOException | RuntimeException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle, session);
            session.closeSocketOnce();
            return formatError(ERR_IO, exceptionMessage(ex));
        }
        session.outputStream = outputStream;
        Thread reader = new Thread(() -> runReaderLoop(session, inputStream), RX_THREAD_NAME);
        reader.setDaemon(true);
        reader.start();
        return null;
    }

    /** Writes bytes synchronously to the RFCOMM output stream. Returns bytes written or negative error. */
    public static int write(long nativeConnHandle, byte[] data) {
        if (data == null) {
            return ERR_INVALID_ARG;
        }
        ClassicSession session = ACTIVE_SESSIONS.get(nativeConnHandle);
        if (session == null || session.isClosed()) {
            return ERR_DISCONNECTED;
        }
        if (data.length == 0) {
            return 0;
        }
        OutputStream out = session.outputStream;
        if (out == null) {
            return ERR_DISCONNECTED;
        }
        synchronized (session.writeLock) {
            if (session.isClosed()) {
                return ERR_DISCONNECTED;
            }
            try {
                out.write(data);
                out.flush();
                return data.length;
            } catch (IOException ex) {
                ACTIVE_SESSIONS.remove(nativeConnHandle, session);
                session.closeSocketOnce();
                return session.closedByLocal.get() ? ERR_DISCONNECTED : ERR_IO;
            } catch (RuntimeException ex) {
                ACTIVE_SESSIONS.remove(nativeConnHandle, session);
                session.closeSocketOnce();
                return ERR_IO;
            }
        }
    }

    /** Closes the RFCOMM socket and unblocks the RX reader loop. Strictly idempotent. */
    public static void closeConnection(long nativeConnHandle) {
        ClassicSession session = ACTIVE_SESSIONS.remove(nativeConnHandle);
        if (session != null) {
            session.closeLocal();
        }
    }

    private static String connectWithTimeout(
            long nativeConnHandle, ClassicSession session, SocketHandle socket, long timeoutMs) {
        AtomicBoolean timedOut = new AtomicBoolean(false);
        ScheduledFuture<?> timeoutTask =
                TIMEOUT_EXECUTOR.schedule(
                        () -> {
                            timedOut.set(true);
                            session.closeSocketOnce();
                        },
                        timeoutMs,
                        TimeUnit.MILLISECONDS);
        try {
            socket.connect();
        } catch (IOException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle, session);
            session.closeSocketOnce();
            if (timedOut.get()) {
                return formatError(ERR_TIMEOUT, "RFCOMM socket connection timed out");
            }
            if (session.closedByLocal.get()) {
                return formatError(ERR_DISCONNECTED, "RFCOMM socket closed during connect");
            }
            return formatError(ERR_IO, exceptionMessage(ex));
        } catch (SecurityException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle, session);
            session.closeSocketOnce();
            return formatError(ERR_PERMISSION, exceptionMessage(ex));
        } catch (RuntimeException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle, session);
            session.closeSocketOnce();
            return formatError(ERR_IO, exceptionMessage(ex));
        } finally {
            timeoutTask.cancel(false);
        }
        if (session.isClosed()) {
            ACTIVE_SESSIONS.remove(nativeConnHandle, session);
            return formatError(
                    timedOut.get() ? ERR_TIMEOUT : ERR_DISCONNECTED,
                    timedOut.get()
                            ? "RFCOMM socket connection timed out"
                            : "RFCOMM socket closed during connect");
        }
        return null;
    }

    private static void runReaderLoop(ClassicSession session, InputStream inputStream) {
        byte[] buffer = new byte[RX_BUFFER_SIZE];
        int disconnectCode = 0;
        String disconnectMsg = "";
        try {
            while (!session.isClosed()) {
                int read = inputStream.read(buffer);
                if (read < 0) {
                    break;
                }
                if (read > 0) {
                    nativeCallbacks.onClassicData(session.connHandle, buffer, read);
                }
            }
        } catch (IOException ex) {
            if (!session.closedByLocal.get()) {
                disconnectCode = ERR_IO;
                disconnectMsg = exceptionMessage(ex);
            }
        } catch (RuntimeException ex) {
            if (!session.closedByLocal.get()) {
                disconnectCode = ERR_INTERNAL;
                disconnectMsg = exceptionMessage(ex);
            }
        } finally {
            ACTIVE_SESSIONS.remove(session.connHandle, session);
            session.closeSocketOnce();
            session.notifyDisconnectedOnce(disconnectCode, disconnectMsg);
        }
    }

    private static BroadcastReceiver createDiscoveryReceiver(long nativeScanHandle) {
        return new BroadcastReceiver() {
            private final java.util.Map<String, Short> signalStrength = new java.util.HashMap<>();

            @Override
            public void onReceive(Context context, Intent intent) {
                if (intent == null || !ACTIVE_DISCOVERIES.containsKey(nativeScanHandle)) {
                    return;
                }
                String action = intent.getAction();
                if (BluetoothDevice.ACTION_FOUND.equals(action) || BluetoothDevice.ACTION_NAME_CHANGED.equals(action)) {
                    BluetoothDevice device = extractBluetoothDevice(intent);
                    if (device == null || device.getAddress() == null) {
                        return;
                    }
                    if (ClassicRfcommTransport.safeDeviceType(device)
                            == BluetoothDevice.DEVICE_TYPE_LE) {
                        return;
                    }
                    if (intent.hasExtra(BluetoothDevice.EXTRA_RSSI)) {
                        signalStrength.put(device.getAddress(), intent.getShortExtra(BluetoothDevice.EXTRA_RSSI, (short) 0));
                    }
                    Short rssi = signalStrength.get(device.getAddress());
                    boolean bonded =
                            ClassicRfcommTransport.safeBondState(device)
                                    == BluetoothDevice.BOND_BONDED;
                    String name = intent.getStringExtra(BluetoothDevice.EXTRA_NAME);
                    if (name == null) name = ClassicRfcommTransport.safeDeviceName(device);
                    nativeCallbacks.onClassicDeviceFound(
                            nativeScanHandle,
                            device.getAddress(),
                            name != null ? name : "",
                            bonded,
                            rssi != null,
                            rssi != null ? rssi : 0,
                            ClassicRfcommTransport.safeDeviceUuids(device));
                } else if (BluetoothAdapter.ACTION_DISCOVERY_FINISHED.equals(action)) {
                    nativeCallbacks.onClassicDiscoveryFinished(nativeScanHandle);
                }
            }
        };
    }

    @SuppressWarnings("deprecation")
    private static BluetoothDevice extractBluetoothDevice(Intent intent) {
        if (ALLBlueAndroidHost.currentSdkInt() >= ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) {
            return intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE, BluetoothDevice.class);
        }
        return intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
    }

    private static void cleanupDiscovery(ActiveDiscovery active) {
        safeUnregisterReceiver(active.context, active.receiver);
        if (ALLBlueAndroidHost.preflightClassicCancelDiscovery().isGranted()) {
            safeCancelDiscovery(active.adapter);
        }
    }

    private static void safeUnregisterReceiver(Context context, BroadcastReceiver receiver) {
        try {
            context.unregisterReceiver(receiver);
        } catch (RuntimeException ignored) {
            // Receiver may already be unregistered.
        }
    }

    private static void safeCancelDiscovery(AdapterHandle adapter) {
        try {
            adapter.cancelDiscovery();
        } catch (RuntimeException ignored) {
            // Ignore adapter shutdown or permission revocation during cancel.
        }
    }

    private static void safeCloseSocket(SocketHandle socket) {
        try {
            socket.close();
        } catch (IOException | RuntimeException ignored) {
            // Best-effort close.
        }
    }

    private static String exceptionMessage(Throwable error) {
        String msg = error.getMessage();
        return (msg != null && !msg.isEmpty()) ? msg : error.getClass().getSimpleName();
    }

    public static int preparePairing(String address, boolean interactive, long timeoutMs) {
        return ClassicPairing.prepare(address, interactive, timeoutMs);
    }

    static native void nativeInit();

    static native void nativeOnClassicDeviceFound(
            long scanHandle,
            String address,
            String name,
            boolean bonded,
            boolean hasRssi,
            int rssi,
            String[] uuids);

    static native void nativeOnClassicDiscoveryFinished(long scanHandle);

    static native void nativeOnClassicData(long connHandle, byte[] data, int length);

    static native void nativeOnClassicDisconnected(long connHandle, int errorCode, String message);

    private static final class JniNativeCallbacks implements NativeCallbacks {
        @Override
        public void onClassicDeviceFound(
                long scanHandle,
                String address,
                String name,
                boolean bonded,
                boolean hasRssi,
                int rssi,
                String[] uuids) {
            nativeOnClassicDeviceFound(scanHandle, address, name, bonded, hasRssi, rssi, uuids);
        }

        @Override
        public void onClassicDiscoveryFinished(long scanHandle) {
            nativeOnClassicDiscoveryFinished(scanHandle);
        }

        @Override
        public void onClassicData(long connHandle, byte[] data, int length) {
            nativeOnClassicData(connHandle, data, length);
        }

        @Override
        public void onClassicDisconnected(long connHandle, int errorCode, String message) {
            nativeOnClassicDisconnected(connHandle, errorCode, message);
        }
    }
}
