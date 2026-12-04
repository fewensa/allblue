package io.allblue.android;

import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothProfile;
import io.allblue.android.BleGattTransport.CharacteristicSnapshot;
import io.allblue.android.BleGattTransport.ServiceSnapshot;
import io.allblue.android.BleGattTransport.SessionCallbacks;
import io.allblue.android.BleGattOperations.GattOp;
import io.allblue.android.BleGattOperations.OpKind;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Per-connection Android BLE GATT state machine enforcing a strict single-in-flight
 * operation queue so overlapping GATT calls never silently drop on Android stacks.
 */
final class BleGattSession {

    static final UUID CCCD_UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");
    static final int REQUESTED_MTU = 517;
    static final int DEFAULT_MTU = 23;
    static final int STATUS_SUCCESS = 0;
    static final int ERROR_GATT_WRITE_REQUEST_BUSY = 201;

    static final int PROPERTY_WRITE_NO_RESPONSE = 0x04;
    static final int PROPERTY_WRITE = 0x08;
    static final int PROPERTY_NOTIFY = 0x10;
    static final int PROPERTY_INDICATE = 0x20;

    static final byte[] CCCD_ENABLE_NOTIFICATION = new byte[] {0x01, 0x00};
    static final byte[] CCCD_ENABLE_INDICATION = new byte[] {0x02, 0x00};

    private static final int MAX_BUSY_RETRIES = 8;

    private final long connHandle;
    private final SessionCallbacks callbacks;
    private final Runnable onClosed;
    private final Object queueLock = new Object();
    private final ArrayDeque<GattOp> opQueue = new ArrayDeque<>();
    private final Map<String, Integer> charPropertiesByKey = new HashMap<>();
    private final AtomicBoolean closed = new AtomicBoolean(false);
    private final AtomicBoolean disconnectNotified = new AtomicBoolean(false);

    private volatile BleGattTransport transport;
    private final int requestedMtu;
    private volatile int negotiatedMtu = DEFAULT_MTU;
    private volatile boolean writeReady = true;

    private GattOp activeOp;
    volatile BleGattTrackedWrite trackedWrite;

    int tryTrackedWrite(BleGattTrackedWrite op) {
        synchronized (queueLock) {
            if (closed.get() || transport == null) return ALLBlueBleBridge.ERR_DISCONNECTED;
            if (!charPropertiesByKey.containsKey(charKey(op.serviceUuid, op.charUuid))) {
                return ALLBlueBleBridge.ERR_NOT_FOUND;
            }
            if (trackedWrite != null || activeOp != null || busyWaitingForCallback || !opQueue.isEmpty()) {
                return BleGattTrackedWrite.PENDING;
            }
            activeOp = op;
            trackedWrite = op;
            int status = BleGattOperations.send(transport, op, ALLBlueAndroidHost.currentSdkInt(), queueLock);
            if (status != STATUS_SUCCESS) {
                activeOp = null;
                trackedWrite = null;
                busyWaitingForCallback = status == ERROR_GATT_WRITE_REQUEST_BUSY;
            }
            writeReady = activeOp == null && !busyWaitingForCallback && opQueue.isEmpty();
            return status;
        }
    }

    void releaseTrackedWrite(long id) {
        synchronized (queueLock) {
            if (trackedWrite != null && trackedWrite.id == id) trackedWrite = null;
        }
    }
    private boolean connectStarted;
    private boolean connectCompleted;
    private boolean busyWaitingForCallback;

    BleGattSession(long connHandle, SessionCallbacks callbacks, Runnable onClosed) {
        this(connHandle, callbacks, onClosed, REQUESTED_MTU);
    }

    BleGattSession(long connHandle, SessionCallbacks callbacks, Runnable onClosed, int mtu) {
        this.requestedMtu = Math.max(DEFAULT_MTU, Math.min(REQUESTED_MTU, mtu));
        this.connHandle = connHandle;
        this.callbacks = callbacks;
        this.onClosed = onClosed;
    }

    void attachTransport(BleGattTransport gattTransport) {
        this.transport = gattTransport;
        if (closed.get() && gattTransport != null) {
            safeDisconnectAndClose(gattTransport);
        }
    }

    void attachTransportIfAbsent(BleGattTransport gattTransport) {
        if (this.transport == null) {
            attachTransport(gattTransport);
        }
    }

    BluetoothGattCallback createAndroidCallback() {
        return BleGattTransport.createAndroidCallback(this);
    }

    int getNegotiatedMtu() {
        return negotiatedMtu;
    }

    boolean isWriteReady() {
        return !closed.get() && writeReady;
    }

    boolean isClosed() {
        return closed.get();
    }

    String enableNotifications(String serviceUuid, String charUuid) {
        if (serviceUuid == null || serviceUuid.isEmpty() || charUuid == null || charUuid.isEmpty()) {
            return ALLBlueBleBridge.formatError(
                    ALLBlueBleBridge.ERR_INVALID_ARG, "Service and characteristic UUIDs are required");
        }
        String normService = normalizeUuid(serviceUuid);
        String normChar = normalizeUuid(charUuid);
        synchronized (queueLock) {
            if (closed.get()) {
                return ALLBlueBleBridge.formatError(
                        ALLBlueBleBridge.ERR_DISCONNECTED, "BLE GATT session is closed");
            }
            Integer props = charPropertiesByKey.get(charKey(normService, normChar));
            if (props == null) {
                return ALLBlueBleBridge.formatError(
                        ALLBlueBleBridge.ERR_NOT_FOUND, "Unknown GATT characteristic");
            }
            byte[] cccdValue;
            if ((props & PROPERTY_NOTIFY) != 0) {
                cccdValue = CCCD_ENABLE_NOTIFICATION;
            } else if ((props & PROPERTY_INDICATE) != 0) {
                cccdValue = CCCD_ENABLE_INDICATION;
            } else {
                return ALLBlueBleBridge.formatError(
                        ALLBlueBleBridge.ERR_UNSUPPORTED,
                        "Characteristic supports neither notify nor indicate");
            }
            opQueue.addLast(
                    new GattOp(OpKind.ENABLE_NOTIFICATIONS, normService, normChar, 0, cccdValue));
        }
        drainQueue();
        return null;
    }

    String writeCharacteristic(
            String serviceUuid, String charUuid, boolean withResponse, byte[] payload) {
        if (serviceUuid == null || serviceUuid.isEmpty()
                || charUuid == null || charUuid.isEmpty()
                || payload == null) {
            return ALLBlueBleBridge.formatError(
                    ALLBlueBleBridge.ERR_INVALID_ARG, "Invalid GATT write arguments");
        }
        GattOp op = BleGattOperations.writeOp(normalizeUuid(serviceUuid), normalizeUuid(charUuid), withResponse, payload);
        synchronized (queueLock) {
            if (closed.get()) {
                return ALLBlueBleBridge.formatError(
                        ALLBlueBleBridge.ERR_DISCONNECTED, "BLE GATT session is closed");
            }
            if (!charPropertiesByKey.containsKey(charKey(op.serviceUuid, op.charUuid))) {
                return ALLBlueBleBridge.formatError(
                        ALLBlueBleBridge.ERR_NOT_FOUND, "Unknown GATT characteristic");
            }
            writeReady = false;
            opQueue.addLast(op);
        }
        drainQueue();
        return null;
    }

    String readCharacteristic(String service, String characteristic) {
        synchronized (queueLock) {
            if (closed.get()) return ALLBlueBleBridge.formatError(ALLBlueBleBridge.ERR_DISCONNECTED, "Closed GATT session");
            Integer props = charPropertiesByKey.get(charKey(service, characteristic));
            if (props == null) return ALLBlueBleBridge.formatError(ALLBlueBleBridge.ERR_NOT_FOUND, "Unknown characteristic");
            if ((props & BluetoothGattCharacteristic.PROPERTY_READ) == 0) return ALLBlueBleBridge.formatError(ALLBlueBleBridge.ERR_UNSUPPORTED, "Characteristic is not readable");
            opQueue.addLast(new GattOp(OpKind.READ_CHAR, service, characteristic, 0, null));
        }
        drainQueue();
        return null;
    }

    void handleRead(byte[] value, int status) {
        if (completeActiveOp(OpKind.READ_CHAR) != null) callbacks.onRead(connHandle, value, status);
        drainQueue();
    }

    String readRssi() {
        synchronized (queueLock) {
            if (closed.get()) {
                return ALLBlueBleBridge.formatError(
                        ALLBlueBleBridge.ERR_DISCONNECTED, "BLE GATT session is closed");
            }
            opQueue.addLast(new GattOp(OpKind.READ_RSSI, null, null, 0, null));
        }
        drainQueue();
        return null;
    }

    void handleConnectionStateChange(int status, int newState) {
        if (closed.get()) {
            return;
        }
        if (newState == BluetoothProfile.STATE_CONNECTED && status == STATUS_SUCCESS) {
            synchronized (queueLock) {
                if (connectStarted || closed.get()) {
                    return;
                }
                connectStarted = true;
                opQueue.addLast(new GattOp(OpKind.REQUEST_MTU, null, null, 0, null));
            }
            drainQueue();
            return;
        }
        boolean wasConnected;
        synchronized (queueLock) {
            wasConnected = connectCompleted;
        }
        if (!wasConnected) {
            int errCode =
                    (newState == BluetoothProfile.STATE_DISCONNECTED && status == STATUS_SUCCESS)
                            ? ALLBlueBleBridge.ERR_DISCONNECTED
                            : ALLBlueBleBridge.ERR_IO;
            callbacks.onConnectFailed(
                    connHandle, errCode, "GATT connection failed (status=" + status + ")");
        }
        closeInternal(wasConnected, status);
    }

    void handleMtuChanged(int mtu, int status) {
        if (closed.get()) {
            return;
        }
        boolean wasInitialMtu = false;
        boolean observed = status == STATUS_SUCCESS && mtu >= DEFAULT_MTU;
        synchronized (queueLock) {
            if (observed) {
                negotiatedMtu = mtu;
            }
            if (activeOp != null && activeOp.kind == OpKind.REQUEST_MTU) {
                activeOp.completed = true;
                activeOp = null;
                wasInitialMtu = true;
                opQueue.addFirst(new GattOp(OpKind.DISCOVER_SERVICES, null, null, 0, null));
            }
        }
        if (observed) callbacks.onMtuChanged(connHandle, mtu);
        if (wasInitialMtu) drainQueue();
    }

    void handleServicesDiscovered(int status) {
        if (closed.get()) {
            return;
        }
        synchronized (queueLock) {
            if (activeOp != null && activeOp.kind == OpKind.DISCOVER_SERVICES) {
                activeOp.completed = true;
                activeOp = null;
            }
        }
        if (status != STATUS_SUCCESS) {
            callbacks.onConnectFailed(
                    connHandle,
                    ALLBlueBleBridge.ERR_IO,
                    "GATT service discovery failed (status=" + status + ")");
            closeInternal(false, status);
            return;
        }
        BleGattTransport gatt = transport;
        List<ServiceSnapshot> services =
                gatt != null ? gatt.getDiscoveredServices() : Collections.emptyList();
        String[] serviceUuids = new String[services.size()];
        int[] serviceCharCounts = new int[services.size()];
        List<String> charUuidsList = new ArrayList<>();
        List<Integer> charPropsList = new ArrayList<>();
        synchronized (queueLock) {
            charPropertiesByKey.clear();
            for (int i = 0; i < services.size(); i++) {
                ServiceSnapshot svc = services.get(i);
                String normSvc = normalizeUuid(svc.uuid);
                serviceUuids[i] = normSvc;
                serviceCharCounts[i] = svc.characteristics.size();
                for (CharacteristicSnapshot chr : svc.characteristics) {
                    String normChr = normalizeUuid(chr.uuid);
                    charUuidsList.add(normChr);
                    charPropsList.add(chr.properties);
                    charPropertiesByKey.putIfAbsent(charKey(normSvc, normChr), chr.properties);
                }
            }
            connectCompleted = true;
            writeReady = true;
        }
        int[] charProps = new int[charPropsList.size()];
        for (int i = 0; i < charPropsList.size(); i++) {
            charProps[i] = charPropsList.get(i);
        }
        callbacks.onConnected(
                connHandle,
                negotiatedMtu,
                serviceUuids,
                serviceCharCounts,
                charUuidsList.toArray(new String[0]),
                charProps);
        drainQueue();
    }

    void handleDescriptorWrite(int status) {
        if (closed.get()) {
            return;
        }
        GattOp finished = completeActiveOp(OpKind.ENABLE_NOTIFICATIONS);
        if (finished != null) {
            callbacks.onSubscribeComplete(connHandle, finished.serviceUuid, finished.charUuid, status);
        }
        drainQueue();
    }

    void handleCharacteristicWrite(int status) {
        if (closed.get()) {
            return;
        }
        GattOp finished = null;
        synchronized (queueLock) {
            if (activeOp != null && activeOp.kind == OpKind.WRITE_CHAR) {
                finished = activeOp;
                finished.completed = true;
                activeOp = null;
            } else if (busyWaitingForCallback) {
                busyWaitingForCallback = false;
            }
        }
        if (finished instanceof BleGattTrackedWrite) {
            ((BleGattTrackedWrite) finished).complete(status);
        } else if (finished != null) {
            callbacks.onWriteComplete(connHandle, status);
        }
        drainQueue();
        notifyWriteReadyIfIdle();
    }

    void handleNotification(String serviceUuid, String charUuid, byte[] value) {
        if (closed.get() || serviceUuid == null || charUuid == null) {
            return;
        }
        byte[] copy = value == null ? new byte[0] : Arrays.copyOf(value, value.length);
        callbacks.onNotification(connHandle, normalizeUuid(serviceUuid), normalizeUuid(charUuid), copy);
    }

    void handleReadRemoteRssi(int rssi, int status) {
        if (closed.get()) {
            return;
        }
        GattOp finished = completeActiveOp(OpKind.READ_RSSI);
        if (finished != null) {
            callbacks.onRssiRead(connHandle, rssi, status);
        }
        drainQueue();
    }

    static void safeDisconnectAndClose(BleGattTransport gatt) { BleGattOperations.safeDisconnectAndClose(gatt); }

    void close() {
        boolean wasConnected;
        synchronized (queueLock) {
            wasConnected = connectCompleted;
        }
        closeInternal(wasConnected, STATUS_SUCCESS);
    }

    private GattOp completeActiveOp(OpKind expectedKind) {
        synchronized (queueLock) {
            if (activeOp != null && activeOp.kind == expectedKind) {
                GattOp finished = activeOp;
                finished.completed = true;
                activeOp = null;
                return finished;
            }
            return null;
        }
    }

    private void closeInternal(boolean notifyDisconnect, int status) {
        if (!closed.compareAndSet(false, true)) {
            return;
        }
        synchronized (queueLock) {
            activeOp = null;
            opQueue.clear();
            busyWaitingForCallback = false;
            writeReady = false;
        }
        BleGattTransport gatt = transport;
        if (gatt != null) {
            safeDisconnectAndClose(gatt);
        }
        if (onClosed != null) {
            onClosed.run();
        }
        if (notifyDisconnect && disconnectNotified.compareAndSet(false, true)) {
            callbacks.onDisconnected(connHandle, status);
        }
    }

    private void drainQueue() {
        while (true) {
            GattOp next;
            BleGattTransport gatt = transport;
            synchronized (queueLock) {
                if (closed.get() || activeOp != null || busyWaitingForCallback
                        || opQueue.isEmpty() || gatt == null) {
                    return;
                }
                next = opQueue.pollFirst();
                activeOp = next;
                if (next.kind == OpKind.WRITE_CHAR) {
                    writeReady = false;
                }
            }
            if (!executeOp(gatt, next)) {
                return;
            }
        }
    }

    private boolean executeOp(BleGattTransport gatt, GattOp op) {
        int sdkInt = ALLBlueAndroidHost.currentSdkInt();
        switch (op.kind) {
            case REQUEST_MTU:
                return executeRequestMtu(gatt, op);
            case DISCOVER_SERVICES:
                return executeDiscoverServices(gatt, op);
            case ENABLE_NOTIFICATIONS:
                return executeEnableNotifications(gatt, op, sdkInt);
            case WRITE_CHAR:
                return executeWriteChar(gatt, op, sdkInt);
            case READ_CHAR:
                try {
                    if (gatt.readCharacteristic(op.serviceUuid, op.charUuid)) return false;
                } catch (RuntimeException ignored) {
                    // Complete the queue entry on a synchronous transport failure.
                }
                clearFailedActiveOp(op);
                callbacks.onRead(connHandle, null, ALLBlueBleBridge.ERR_IO);
                return true;
            case READ_RSSI:
                return executeReadRssi(gatt, op);
            default:
                return false;
        }
    }

    private boolean executeRequestMtu(BleGattTransport gatt, GattOp op) {
        boolean started;
        try {
            started = gatt.requestMtu(requestedMtu);
        } catch (RuntimeException ex) {
            started = false;
        }
        if (started) {
            return false;
        }
        synchronized (queueLock) {
            if (activeOp == op && !op.completed) {
                negotiatedMtu = DEFAULT_MTU;
                activeOp = null;
                op.completed = true;
                opQueue.addFirst(new GattOp(OpKind.DISCOVER_SERVICES, null, null, 0, null));
            }
        }
        return true;
    }

    private boolean executeDiscoverServices(BleGattTransport gatt, GattOp op) {
        boolean started;
        try {
            started = gatt.discoverServices();
        } catch (RuntimeException ex) {
            started = false;
        }
        if (started) {
            return false;
        }
        clearFailedActiveOp(op);
        callbacks.onConnectFailed(
                connHandle, ALLBlueBleBridge.ERR_IO, "BluetoothGatt.discoverServices() returned false");
        closeInternal(false, ALLBlueBleBridge.ERR_IO);
        return false;
    }

    private boolean executeEnableNotifications(BleGattTransport gatt, GattOp op, int sdkInt) {
        int status;
        try {
            status = gatt.enableCccd(op.serviceUuid, op.charUuid, op.payload, sdkInt);
        } catch (SecurityException ex) {
            status = ALLBlueBleBridge.ERR_PERMISSION;
        } catch (RuntimeException ex) {
            status = ALLBlueBleBridge.ERR_IO;
        }
        if (status == STATUS_SUCCESS) {
            return false;
        }
        clearFailedActiveOp(op);
        callbacks.onSubscribeComplete(connHandle, op.serviceUuid, op.charUuid, status);
        return true;
    }

    private boolean executeWriteChar(BleGattTransport gatt, GattOp op, int sdkInt) {
        int status = BleGattOperations.send(gatt, op, sdkInt, queueLock);
        if (status == STATUS_SUCCESS) {
            return false;
        }
        if (sdkInt >= ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU
                && status == ERROR_GATT_WRITE_REQUEST_BUSY
                && op.busyRetries < MAX_BUSY_RETRIES) {
            synchronized (queueLock) {
                if (activeOp == op && !op.completed && !closed.get()) {
                    op.busyRetries++;
                    activeOp = null;
                    writeReady = false;
                    busyWaitingForCallback = true;
                    opQueue.addFirst(op);
                }
            }
            return false;
        }
        clearFailedActiveOp(op);
        callbacks.onWriteComplete(connHandle, status);
        notifyWriteReadyIfIdle();
        return true;
    }

    private boolean executeReadRssi(BleGattTransport gatt, GattOp op) {
        boolean started;
        try {
            started = gatt.readRemoteRssi();
        } catch (RuntimeException ex) {
            started = false;
        }
        if (started) {
            return false;
        }
        clearFailedActiveOp(op);
        callbacks.onRssiRead(connHandle, 0, ALLBlueBleBridge.ERR_IO);
        return true;
    }

    private void clearFailedActiveOp(GattOp op) {
        synchronized (queueLock) {
            if (activeOp == op && !op.completed) {
                activeOp = null;
                op.completed = true;
            }
        }
    }

    private void notifyWriteReadyIfIdle() {
        boolean shouldNotify;
        synchronized (queueLock) {
            shouldNotify =
                    !closed.get()
                            && activeOp == null
                            && !busyWaitingForCallback
                            && opQueue.isEmpty();
            if (shouldNotify) {
                writeReady = true;
            }
        }
        if (shouldNotify) {
            callbacks.onWriteReady(connHandle);
        }
    }

    private static String normalizeUuid(String uuid) {
        return uuid.trim().toLowerCase(Locale.ROOT);
    }

    private static String charKey(String serviceUuid, String charUuid) {
        return serviceUuid + "/" + charUuid;
    }
}
