package io.allblue.android;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanRecord;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.ParcelUuid;
import android.util.SparseArray;
import io.allblue.android.ALLBlueAndroidHost.PermissionPreflightResult;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Android BLE bridge exposing permission-checked discovery and single-in-flight
 * {@link BluetoothGatt} session lifecycle methods to the Rust JNI backend.
 */
public final class ALLBlueBleBridge {

    static final int ERR_INVALID_ARG = -1;
    static final int ERR_NOT_FOUND = -2;
    static final int ERR_PERMISSION = -3;
    static final int ERR_TIMEOUT = -4;
    static final int ERR_DISCONNECTED = -5;
    static final int ERR_PACKET_TOO_BIG = -6;
    static final int ERR_UNSUPPORTED = -7;
    static final int ERR_BUSY = -8;
    static final int ERR_IO = -9;
    static final int ERR_INTERNAL = -10;

    private static final int API_ANDROID_6_MARSHMALLOW = 23;
    private static final int API_ANDROID_8_OREO = 26;

    private static final ConcurrentHashMap<Long, ActiveScan> ACTIVE_SCANS =
            new ConcurrentHashMap<>();
    private static final ConcurrentHashMap<Long, BleGattSession> ACTIVE_SESSIONS =
            new ConcurrentHashMap<>();

    private static volatile NativeCallbacks nativeCallbacks = new JniNativeCallbacks();

    private ALLBlueBleBridge() {}

    interface NativeCallbacks extends BleGattTransport.SessionCallbacks {
        void onScanResult(
                long scanHandle,
                String address,
                String name,
                int rssi,
                boolean connectable,
                String[] serviceUuids,
                int[] manufacturerIds,
                byte[][] manufacturerData,
                String localName,
                int txPowerDbm,
                String[] serviceDataUuids,
                byte[][] serviceData);

        void onScanFailed(long scanHandle, int errorCode);
    }

    private static final class ActiveScan {
        final BluetoothLeScanner scanner;
        final ScanCallback callback;

        ActiveScan(BluetoothLeScanner scanner, ScanCallback callback) {
            this.scanner = scanner;
            this.callback = callback;
        }
    }

    static void setCallbacksForTesting(NativeCallbacks callbacks) {
        nativeCallbacks = callbacks != null ? callbacks : new JniNativeCallbacks();
    }

    static void resetForTesting() {
        for (Long handle : new ArrayList<>(ACTIVE_SCANS.keySet())) {
            stopScan(handle);
        }
        ACTIVE_SCANS.clear();
        for (Long handle : new ArrayList<>(ACTIVE_SESSIONS.keySet())) {
            closeConnection(handle);
        }
        ACTIVE_SESSIONS.clear();
        nativeCallbacks = new JniNativeCallbacks();
    }

    static String formatError(int errorCode, String message) {
        return errorCode + ":" + (message != null ? message : "Bluetooth error");
    }

    /**
     * Returns currently GATT-connected BLE devices. Element 0 is {@code ""} on success
     * followed by {@code (address, name)} pairs, or {@code "<errorCode>:<message>"} on error.
     */
    public static String[] getConnectedDevices() {
        PermissionPreflightResult preflight = ALLBlueAndroidHost.preflightBleConnect();
        if (!preflight.isGranted()) {
            return new String[] {formatError(ERR_PERMISSION, preflight.getDiagnosticMessage())};
        }
        String bleError = checkBleAvailableAndEnabled(false);
        if (bleError != null) {
            return new String[] {bleError};
        }
        try {
            BluetoothManager manager = ALLBlueAndroidHost.getBluetoothManager();
            if (manager == null) {
                return new String[] {
                    formatError(ERR_UNSUPPORTED, "BluetoothManager is unavailable on this device")
                };
            }
            List<BluetoothDevice> devices = manager.getConnectedDevices(BluetoothProfile.GATT);
            if (devices == null || devices.isEmpty()) {
                return new String[] {""};
            }
            List<String> encoded = new ArrayList<>(1 + devices.size() * 2);
            encoded.add("");
            for (BluetoothDevice device : devices) {
                if (device == null || device.getAddress() == null) {
                    continue;
                }
                encoded.add(device.getAddress());
                String name = safeDeviceName(device);
                encoded.add(name != null ? name : "");
            }
            return encoded.toArray(new String[0]);
        } catch (SecurityException ex) {
            return new String[] {formatError(ERR_PERMISSION, exceptionMessage(ex))};
        } catch (RuntimeException ex) {
            return new String[] {formatError(ERR_IO, exceptionMessage(ex))};
        }
    }

    /**
     * Starts an active low-latency BLE scan routed to {@code nativeScanHandle}.
     * Returns {@code null} on success or {@code "<errorCode>:<message>"} on failure.
     */
    public static String startScan(long nativeScanHandle) {
        PermissionPreflightResult preflight = ALLBlueAndroidHost.preflightBleScan();
        if (!preflight.isGranted()) {
            return formatError(ERR_PERMISSION, preflight.getDiagnosticMessage());
        }
        String bleError = checkBleAvailableAndEnabled(true);
        if (bleError != null) {
            return bleError;
        }
        try {
            BluetoothAdapter adapter = ALLBlueAndroidHost.getBluetoothAdapter();
            if (adapter == null) {
                return formatError(ERR_UNSUPPORTED, "BluetoothAdapter is unavailable");
            }
            BluetoothLeScanner scanner = adapter.getBluetoothLeScanner();
            if (scanner == null) {
                return formatError(ERR_UNSUPPORTED, "BluetoothLeScanner is unavailable");
            }
            ScanSettings settings =
                    new ScanSettings.Builder()
                            .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
                            .build();
            ScanCallback callback =
                    new ScanCallback() {
                        @Override
                        public void onScanResult(int callbackType, ScanResult result) {
                            forwardScanResult(nativeScanHandle, result);
                        }

                        @Override
                        public void onBatchScanResults(List<ScanResult> results) {
                            if (results == null) {
                                return;
                            }
                            for (ScanResult result : results) {
                                forwardScanResult(nativeScanHandle, result);
                            }
                        }

                        @Override
                        public void onScanFailed(int errorCode) {
                            ACTIVE_SCANS.remove(nativeScanHandle);
                            nativeCallbacks.onScanFailed(nativeScanHandle, errorCode);
                        }
                    };
            ActiveScan active = new ActiveScan(scanner, callback);
            ActiveScan previous = ACTIVE_SCANS.put(nativeScanHandle, active);
            if (previous != null) {
                safeStopScan(previous);
            }
            scanner.startScan(null, settings, callback);
            return null;
        } catch (SecurityException ex) {
            ACTIVE_SCANS.remove(nativeScanHandle);
            return formatError(ERR_PERMISSION, exceptionMessage(ex));
        } catch (IllegalStateException ex) {
            ACTIVE_SCANS.remove(nativeScanHandle);
            return formatError(ERR_IO, exceptionMessage(ex));
        } catch (RuntimeException ex) {
            ACTIVE_SCANS.remove(nativeScanHandle);
            return formatError(ERR_INTERNAL, exceptionMessage(ex));
        }
    }

    /** Stops an active BLE scan if still registered. Strictly idempotent. */
    public static void stopScan(long nativeScanHandle) {
        ActiveScan active = ACTIVE_SCANS.remove(nativeScanHandle);
        if (active != null) {
            safeStopScan(active);
        }
    }

    /**
     * Initiates a BLE GATT connection over {@link BluetoothDevice#TRANSPORT_LE}.
     * Returns {@code null} when the connection attempt has started, or an error string.
     */
    public static String connect(long nativeConnHandle, String address) {
        return connect(nativeConnHandle, address, BleGattSession.REQUESTED_MTU);
    }

    public static String connect(long nativeConnHandle, String address, int mtu) {
        if (address == null || address.isEmpty()) {
            return formatError(ERR_INVALID_ARG, "BLE device address is empty");
        }
        PermissionPreflightResult preflight = ALLBlueAndroidHost.preflightBleConnect();
        if (!preflight.isGranted()) {
            return formatError(ERR_PERMISSION, preflight.getDiagnosticMessage());
        }
        String bleError = checkBleAvailableAndEnabled(false);
        if (bleError != null) {
            return bleError;
        }
        try {
            Context context = ALLBlueAndroidHost.requireContext();
            BluetoothAdapter adapter = ALLBlueAndroidHost.getBluetoothAdapter();
            if (adapter == null) {
                return formatError(ERR_UNSUPPORTED, "BluetoothAdapter is unavailable");
            }
            BluetoothDevice device = adapter.getRemoteDevice(address);
            BleGattSession session =
                    new BleGattSession(
                            nativeConnHandle,
                            nativeCallbacks,
                            () -> ACTIVE_SESSIONS.remove(nativeConnHandle), mtu);
            BleGattSession previous = ACTIVE_SESSIONS.put(nativeConnHandle, session);
            if (previous != null) {
                previous.close();
            }
            BluetoothGattCallback callback = session.createAndroidCallback();
            BluetoothGatt gatt = connectGattLe(device, context, callback);
            if (gatt == null) {
                session.close();
                return formatError(ERR_IO, "BluetoothDevice.connectGatt returned null");
            }
            session.attachTransport(new BleGattTransport.AndroidGattTransport(gatt));
            return null;
        } catch (SecurityException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle);
            return formatError(ERR_PERMISSION, exceptionMessage(ex));
        } catch (IllegalArgumentException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle);
            return formatError(ERR_INVALID_ARG, exceptionMessage(ex));
        } catch (RuntimeException ex) {
            ACTIVE_SESSIONS.remove(nativeConnHandle);
            return formatError(ERR_IO, exceptionMessage(ex));
        }
    }

    /** Enqueues CCCD enablement (0x2902) for a discovered characteristic. */
    public static String enableNotifications(
            long nativeConnHandle, String serviceUuid, String charUuid) {
        BleGattSession session = ACTIVE_SESSIONS.get(nativeConnHandle);
        if (session == null) {
            return formatError(ERR_DISCONNECTED, "Unknown or closed BLE connection handle");
        }
        return session.enableNotifications(serviceUuid, charUuid);
    }

    /** Enqueues a GATT characteristic write through the single-in-flight queue. */
    static BleGattSession session(long handle) {
        return ACTIVE_SESSIONS.get(handle);
    }

    public static String writeCharacteristic(
            long nativeConnHandle,
            String serviceUuid,
            String charUuid,
            boolean withResponse,
            byte[] payload) {
        BleGattSession session = ACTIVE_SESSIONS.get(nativeConnHandle);
        if (session == null) {
            return formatError(ERR_DISCONNECTED, "Unknown or closed BLE connection handle");
        }
        return session.writeCharacteristic(serviceUuid, charUuid, withResponse, payload);
    }

    public static String readCharacteristic(long handle, String service, String characteristic) {
        BleGattSession session = ACTIVE_SESSIONS.get(handle);
        if (session == null) return formatError(ERR_DISCONNECTED, "Closed GATT session");
        return session.readCharacteristic(service, characteristic);
    }

    /** Enqueues a remote RSSI read on the active connection. */
    public static String readRssi(long nativeConnHandle) {
        BleGattSession session = ACTIVE_SESSIONS.get(nativeConnHandle);
        if (session == null) {
            return formatError(ERR_DISCONNECTED, "Unknown or closed BLE connection handle");
        }
        return session.readRssi();
    }

    /** Returns the currently negotiated ATT MTU (defaulting to 23). */
    public static int getNegotiatedMtu(long nativeConnHandle) {
        BleGattSession session = ACTIVE_SESSIONS.get(nativeConnHandle);
        return session != null ? session.getNegotiatedMtu() : BleGattSession.DEFAULT_MTU;
    }

    /** Returns whether the GATT queue is currently ready to accept the next write. */
    public static boolean isWriteReady(long nativeConnHandle) {
        BleGattSession session = ACTIVE_SESSIONS.get(nativeConnHandle);
        return session != null && session.isWriteReady();
    }

    /** Disconnects and closes {@link BluetoothGatt} idempotently to avoid clientIf leaks. */
    public static void closeConnection(long nativeConnHandle) {
        BleGattSession session = ACTIVE_SESSIONS.remove(nativeConnHandle);
        if (session != null) {
            session.close();
        }
    }

    static void registerSessionForTesting(long handle, BleGattSession session) {
        ACTIVE_SESSIONS.put(handle, session);
    }

    private static BluetoothGatt connectGattLe(
            BluetoothDevice device, Context context, BluetoothGattCallback callback) {
        if (ALLBlueAndroidHost.currentSdkInt() >= API_ANDROID_6_MARSHMALLOW) {
            return device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE);
        }
        return device.connectGatt(context, false, callback);
    }

    /** Reads adapter state without discovery, permission requests or activation. */
    public static int adapterState() {
        Context context = ALLBlueAndroidHost.getContextOrNull();
        if (context == null) return 0;
        try {
            PackageManager pm = context.getPackageManager();
            if (pm != null && !pm.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)) return 4;
            if (!ALLBlueAndroidHost.preflightBleConnect().isGranted()) return 3;
            BluetoothAdapter adapter = ALLBlueAndroidHost.getBluetoothAdapter();
            if (adapter == null) return 4;
            switch (adapter.getState()) {
                case BluetoothAdapter.STATE_ON: return 1;
                case BluetoothAdapter.STATE_OFF: return 2;
                default: return 0;
            }
        } catch (SecurityException denied) {
            return 3;
        }
    }

    private static String checkBleAvailableAndEnabled(boolean requireScanner) {
        Context context = ALLBlueAndroidHost.getContextOrNull();
        if (context == null) {
            return formatError(
                    ERR_PERMISSION,
                    "ALLBlueAndroidHost is not initialized; call ALLBlueAndroidHost.initialize(context) first");
        }
        PackageManager pm = context.getPackageManager();
        if (pm != null && !pm.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)) {
            return formatError(ERR_UNSUPPORTED, "Bluetooth Low Energy is not supported on this device");
        }
        BluetoothManager manager = ALLBlueAndroidHost.getBluetoothManager();
        if (manager == null) {
            return formatError(ERR_UNSUPPORTED, "BluetoothManager is unavailable on this device");
        }
        BluetoothAdapter adapter = manager.getAdapter();
        if (adapter == null) {
            return formatError(ERR_UNSUPPORTED, "BluetoothAdapter is unavailable on this device");
        }
        if (!adapter.isEnabled()) {
            return formatError(ERR_IO, "Bluetooth adapter is disabled");
        }
        if (requireScanner && adapter.getBluetoothLeScanner() == null) {
            return formatError(ERR_UNSUPPORTED, "BluetoothLeScanner is unavailable on this device");
        }
        return null;
    }

    private static void forwardScanResult(long nativeScanHandle, ScanResult result) {
        if (result == null || !ACTIVE_SCANS.containsKey(nativeScanHandle)) {
            return;
        }
        BluetoothDevice device = result.getDevice();
        if (device == null || device.getAddress() == null) {
            return;
        }
        ScanRecord record = result.getScanRecord();
        String localName = record != null ? record.getDeviceName() : null;
        String name = safeDeviceName(device);
        if (name == null || name.isEmpty()) name = localName;
        int rssi = result.getRssi();
        boolean connectable =
                ALLBlueAndroidHost.currentSdkInt() >= API_ANDROID_8_OREO
                        ? result.isConnectable()
                        : true;

        String[] serviceUuids = extractServiceUuids(record);
        ManufacturerFrames frames = new ManufacturerFrames(record == null ? null : record.getBytes(),
                record == null ? null : record.getManufacturerSpecificData());
        Map<ParcelUuid, byte[]> serviceData = record == null ? Collections.emptyMap() : record.getServiceData();
        if (serviceData == null) serviceData = Collections.emptyMap();
        String[] keys = new String[serviceData.size()];
        byte[][] values = new byte[keys.length][];
        int i = 0;
        for (Map.Entry<ParcelUuid, byte[]> entry : serviceData.entrySet()) {
            keys[i] = entry.getKey().toString();
            values[i++] = entry.getValue().clone();
        }
        nativeCallbacks.onScanResult(
                nativeScanHandle,
                device.getAddress(),
                name != null ? name : "",
                rssi,
                connectable,
                serviceUuids,
                frames.companyIds(),
                frames.data.toArray(new byte[0][]),
                localName,
                record == null ? Integer.MIN_VALUE : record.getTxPowerLevel(),
                keys,
                values);
    }

    static final class ManufacturerFrames {
        final List<Integer> ids = new ArrayList<>();
        final List<byte[]> data = new ArrayList<>();

        ManufacturerFrames(byte[] raw, SparseArray<byte[]> grouped) {
            Set<Integer> observed = new HashSet<>();
            for (int i = 0; raw != null && i < raw.length;) {
                int length = raw[i++] & 0xff;
                if (length == 0 || length > raw.length - i) break;
                if (length >= 3 && (raw[i] & 0xff) == 0xff) {
                    int company = (raw[i + 1] & 0xff) | ((raw[i + 2] & 0xff) << 8);
                    ids.add(company);
                    observed.add(company);
                    data.add(Arrays.copyOfRange(raw, i + 3, i + length));
                }
                i += length;
            }
            for (int i = 0; grouped != null && i < grouped.size(); i++) {
                int company = grouped.keyAt(i);
                if (observed.contains(company)) continue;
                ids.add(company);
                byte[] payload = grouped.valueAt(i);
                data.add(payload == null ? new byte[0] : payload.clone());
            }
        }

        int[] companyIds() {
            int[] result = new int[ids.size()];
            for (int i = 0; i < result.length; i++) result[i] = ids.get(i);
            return result;
        }
    }

    private static String[] extractServiceUuids(ScanRecord record) {
        if (record == null) {
            return new String[0];
        }
        List<ParcelUuid> uuids = record.getServiceUuids();
        if (uuids == null || uuids.isEmpty()) {
            return new String[0];
        }
        List<String> out = new ArrayList<>(uuids.size());
        for (ParcelUuid parcel : uuids) {
            if (parcel != null && parcel.getUuid() != null) {
                out.add(parcel.getUuid().toString());
            }
        }
        return out.toArray(new String[0]);
    }

    private static void safeStopScan(ActiveScan active) {
        try {
            active.scanner.stopScan(active.callback);
        } catch (RuntimeException ignored) {
            // Adapter may already be off or permission revoked during teardown.
        }
    }

    private static String safeDeviceName(BluetoothDevice device) {
        try {
            return device.getName();
        } catch (SecurityException ignored) {
            return null;
        }
    }

    private static String exceptionMessage(Throwable error) {
        String msg = error.getMessage();
        return (msg != null && !msg.isEmpty()) ? msg : error.getClass().getSimpleName();
    }

    static native void nativeInit();

    static native void nativeOnBleScanResult(
            long scanHandle,
            String address,
            String name,
            int rssi,
            boolean connectable,
            String[] serviceUuids,
            int[] manufacturerIds,
            byte[][] manufacturerData);

    static native void nativeOnBleScanResultV2(long scanHandle, String address, String name,
            int rssi, boolean connectable, String[] serviceUuids, int[] manufacturerIds,
            byte[][] manufacturerData, String localName, int txPowerDbm,
            String[] serviceDataUuids, byte[][] serviceData);

    static native void nativeOnBleScanFailed(long scanHandle, int errorCode);

    static native void nativeOnBleConnected(
            long connHandle,
            int mtu,
            String[] serviceUuids,
            int[] serviceCharCounts,
            String[] charUuids,
            int[] charProperties);

    static native void nativeOnBleConnectFailed(long connHandle, int errorCode, String message);

    static native void nativeOnBleDisconnected(long connHandle, int status);

    static native void nativeOnBleMtuChanged(long connHandle, int mtu);

    static native void nativeOnBleSubscribeComplete(
            long connHandle, String serviceUuid, String charUuid, int status);

    static native void nativeOnBleNotification(
            long connHandle, String serviceUuid, String charUuid, byte[] value);

    static native void nativeOnBleWriteComplete(long connHandle, int status);

    static native void nativeOnBleWriteReady(long connHandle);

    static native void nativeOnBleRead(long handle, byte[] value, int status);

    static native void nativeOnBleRssiRead(long connHandle, int rssi, int status);

    private static final class JniNativeCallbacks implements NativeCallbacks {
        private volatile boolean legacyScan;

        @Override
        public void onScanResult(
                long scanHandle,
                String address,
                String name,
                int rssi,
                boolean connectable,
                String[] serviceUuids,
                int[] manufacturerIds,
                byte[][] manufacturerData,
                String localName,
                int txPowerDbm,
                String[] serviceDataUuids,
                byte[][] serviceData) {
            if (!legacyScan) {
                try {
                    nativeOnBleScanResultV2(scanHandle, address, name, rssi, connectable,
                            serviceUuids, manufacturerIds, manufacturerData, localName, txPowerDbm,
                            serviceDataUuids, serviceData);
                    return;
                } catch (UnsatisfiedLinkError oldLibrary) {
                    legacyScan = true;
                }
            }
            nativeOnBleScanResult(
                    scanHandle,
                    address,
                    name,
                    rssi,
                    connectable,
                    serviceUuids,
                    manufacturerIds,
                    manufacturerData);
        }

        @Override
        public void onScanFailed(long scanHandle, int errorCode) {
            nativeOnBleScanFailed(scanHandle, errorCode);
        }

        @Override
        public void onConnected(
                long connHandle,
                int mtu,
                String[] serviceUuids,
                int[] serviceCharCounts,
                String[] charUuids,
                int[] charProperties) {
            nativeOnBleConnected(
                    connHandle, mtu, serviceUuids, serviceCharCounts, charUuids, charProperties);
        }

        @Override
        public void onConnectFailed(long connHandle, int errorCode, String message) {
            nativeOnBleConnectFailed(connHandle, errorCode, message);
        }

        @Override
        public void onDisconnected(long connHandle, int status) {
            nativeOnBleDisconnected(connHandle, status);
        }

        @Override
        public void onMtuChanged(long connHandle, int mtu) {
            nativeOnBleMtuChanged(connHandle, mtu);
        }

        @Override
        public void onSubscribeComplete(
                long connHandle, String serviceUuid, String charUuid, int status) {
            nativeOnBleSubscribeComplete(connHandle, serviceUuid, charUuid, status);
        }

        @Override
        public void onNotification(
                long connHandle, String serviceUuid, String charUuid, byte[] value) {
            nativeOnBleNotification(connHandle, serviceUuid, charUuid, value);
        }

        @Override
        public void onWriteComplete(long connHandle, int status) {
            nativeOnBleWriteComplete(connHandle, status);
        }

        @Override
        public void onWriteReady(long connHandle) {
            nativeOnBleWriteReady(connHandle);
        }

        @Override
        public void onRead(long handle, byte[] value, int status) { nativeOnBleRead(handle, value, status); }

        @Override
        public void onRssiRead(long connHandle, int rssi, int status) {
            nativeOnBleRssiRead(connHandle, rssi, status);
        }
    }
}
