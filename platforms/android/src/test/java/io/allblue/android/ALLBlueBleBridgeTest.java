package io.allblue.android;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import android.app.Application;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothProfile;
import android.content.Context;
import android.content.pm.PackageManager;
import io.allblue.android.BleGattTransport.CharacteristicSnapshot;
import io.allblue.android.BleGattTransport.ServiceSnapshot;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Deque;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class ALLBlueBleBridgeTest {

    private static final String SVC_FF00 = "0000ff00-0000-1000-8000-00805f9b34fb";
    private static final String CHR_FF01 = "0000ff01-0000-1000-8000-00805f9b34fb";
    private static final String CHR_FF02 = "0000ff02-0000-1000-8000-00805f9b34fb";
    private static final String CHR_FF03 = "0000ff03-0000-1000-8000-00805f9b34fb";
    private static final String CHR_IND = "0000ff04-0000-1000-8000-00805f9b34fb";

    @BeforeEach
    void setUp() {
        ALLBlueBleBridge.resetForTesting();
        ALLBlueAndroidHost.resetForTesting();
    }

    @AfterEach
    void tearDown() {
        ALLBlueBleBridge.resetForTesting();
        ALLBlueAndroidHost.resetForTesting();
    }

    @Test
    void passiveStateDistinguishesUninitializedDeniedAndMissingAdapter() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        assertEquals(0, ALLBlueBleBridge.adapterState());
        ALLBlueAndroidHost.initialize(new StubApp(Set.of(), null));
        assertEquals(3, ALLBlueBleBridge.adapterState());
        ALLBlueAndroidHost.resetForTesting();
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        ALLBlueAndroidHost.initialize(new StubApp(Set.of(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT), null));
        assertEquals(4, ALLBlueBleBridge.adapterState());
    }

    @Test
    void deviceTextEndsAtTheFirstNul() {
        assertEquals("Sensor ☀", DeviceText.sanitize("Sensor ☀\0\0"));
        assertEquals("Printer", DeviceText.sanitize("Printer\0ignored"));
        assertNull(DeviceText.sanitize("\0\0"));
        assertNull(DeviceText.sanitize(""));
        assertNull(DeviceText.sanitize(null));
    }

    @Test
    void manufacturerFramesPreserveRepeatedCompanyIdsAndIgnoreTruncatedTail() {
        // tests/sdk-contract/fixtures/ble-advertisement.json, encoded as BLE AD structures.
        byte[] raw = {7, -1, 76, 0, 2, 21, 0, -1,
                      5, -1, 0x34, 0x12, 0, -128,
                      5, -1, 76, 0, 16, 0,
                      5, -1};
        BleScanAdvertisement.ManufacturerFrames frames = new BleScanAdvertisement.ManufacturerFrames(raw, null);
        assertArrayEquals(new int[]{76, 4660, 76}, frames.companyIds());
        Arrays.fill(raw, (byte)0);
        assertArrayEquals(new byte[]{2, 21, 0, -1}, frames.data.get(0));
        assertArrayEquals(new byte[]{0, -128}, frames.data.get(1));
        assertArrayEquals(new byte[]{16, 0}, frames.data.get(2));
        assertEquals(0, new BleScanAdvertisement.ManufacturerFrames(null, null).companyIds().length);
    }

    @Test
    void preflightReturnsStructuredErrorCodesWithoutThrowing() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);

        // Uninitialized host returns ERR_PERMISSION (-3).
        String scanErr = ALLBlueBleBridge.startScan(1L);
        assertNotNull(scanErr);
        assertTrue(scanErr.startsWith("-3:"), scanErr);

        String[] connected = ALLBlueBleBridge.getConnectedDevices();
        assertEquals(1, connected.length);
        assertTrue(connected[0].startsWith("-3:"), connected[0]);

        String connErr = ALLBlueBleBridge.connect(2L, "AA:BB:CC:DD:EE:FF");
        assertNotNull(connErr);
        assertTrue(connErr.startsWith("-3:"), connErr);

        // Host initialized with permissions but no BluetoothManager -> ERR_UNSUPPORTED (-7).
        Set<String> perms =
                Set.of(
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);
        ALLBlueAndroidHost.initialize(new StubApp(perms, null));
        String unsupported = ALLBlueBleBridge.connect(3L, "AA:BB:CC:DD:EE:FF");
        assertNotNull(unsupported);
        assertTrue(unsupported.startsWith("-7:"), unsupported);
    }

    @Test
    void connectSequenceNegotiatesMtuBeforeServiceDiscoveryAndFallsBackTo23OnFailure() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        RecordingCallbacks cb = new RecordingCallbacks();
        FakeGattTransport gatt = new FakeGattTransport(sampleServices());
        BleGattSession session = new BleGattSession(10L, cb, () -> {});
        session.attachTransport(gatt);

        session.handleConnectionStateChange(0, BluetoothProfile.STATE_CONNECTED);
        assertEquals(List.of("requestMtu:517"), gatt.events);

        session.handleMtuChanged(247, 0);
        assertEquals(List.of("requestMtu:517", "discoverServices"), gatt.events);
        assertEquals(247, session.getNegotiatedMtu());

        session.handleServicesDiscovered(0);
        assertEquals(1, cb.connectedCount);
        assertEquals(247, cb.connectedMtu);
        assertTrue(session.isWriteReady());

        // Second session where requestMtu returns false still discovers services with MTU 23.
        RecordingCallbacks cb2 = new RecordingCallbacks();
        FakeGattTransport gatt2 = new FakeGattTransport(sampleServices());
        gatt2.failRequestMtu = true;
        BleGattSession session2 = new BleGattSession(11L, cb2, () -> {});
        session2.attachTransport(gatt2);

        session2.handleConnectionStateChange(0, BluetoothProfile.STATE_CONNECTED);
        assertEquals(List.of("requestMtu:517", "discoverServices"), gatt2.events);
        session2.handleServicesDiscovered(0);
        assertEquals(1, cb2.connectedCount);
        assertEquals(23, cb2.connectedMtu);
    }

    @Test
    void singleInFlightQueueSerializesFlowCccdBeforeNotifyCccdAndWrites() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        RecordingCallbacks cb = new RecordingCallbacks();
        FakeGattTransport gatt = new FakeGattTransport(sampleServices());
        BleGattSession session = connectedSession(20L, cb, gatt);
        gatt.events.clear();

        // Rapidly enqueue flow CCCD, notify CCCD, indicate CCCD, and two writes.
        assertNull(session.enableNotifications(SVC_FF00, CHR_FF03));
        assertNull(session.enableNotifications(SVC_FF00, CHR_FF01));
        assertNull(session.enableNotifications(SVC_FF00, CHR_IND));
        assertNull(session.writeCharacteristic(SVC_FF00, CHR_FF02, false, new byte[] {1, 2}));
        assertNull(session.writeCharacteristic(SVC_FF00, CHR_FF02, true, new byte[] {3, 4}));

        // Strictly one op in flight: flow FF03 CCCD only.
        assertEquals(1, gatt.events.size());
        assertEquals("cccd:" + CHR_FF03 + ":0100:sdk33", gatt.events.get(0));
        assertFalse(session.isWriteReady());

        // Completing FF03 dispatches FF01 (strictly after FF03).
        session.handleDescriptorWrite(0);
        assertEquals(List.of(CHR_FF03 + ":0"), cb.subscribed);
        assertEquals(2, gatt.events.size());
        assertEquals("cccd:" + CHR_FF01 + ":0100:sdk33", gatt.events.get(1));

        // Completing FF01 dispatches indicate-only characteristic with [0x02, 0x00].
        session.handleDescriptorWrite(0);
        assertEquals(3, gatt.events.size());
        assertEquals("cccd:" + CHR_IND + ":0200:sdk33", gatt.events.get(2));

        // Completing indicate CCCD dispatches first write; second write still waits.
        session.handleDescriptorWrite(0);
        assertEquals(4, gatt.events.size());
        assertEquals("write:" + CHR_FF02 + ":type1:len2:sdk33", gatt.events.get(3));
        assertFalse(session.isWriteReady());

        // First write completes -> second write runs; writeReady stays false until queue empties.
        session.handleCharacteristicWrite(0);
        assertEquals(List.of(0), cb.writeStatuses);
        assertEquals(5, gatt.events.size());
        assertEquals("write:" + CHR_FF02 + ":type2:len2:sdk33", gatt.events.get(4));
        assertEquals(0, cb.writeReadyCount);

        // Second write completes -> queue idle, writeReady flips true and fires callback.
        session.handleCharacteristicWrite(0);
        assertEquals(List.of(0, 0), cb.writeStatuses);
        assertTrue(session.isWriteReady());
        assertEquals(1, cb.writeReadyCount);
    }

    @Test
    void api30LegacyWritePathAndApi33BusyRecovery() {
        // API 30 path.
        ALLBlueAndroidHost.setSdkIntForTesting(30);
        RecordingCallbacks cb30 = new RecordingCallbacks();
        FakeGattTransport gatt30 = new FakeGattTransport(sampleServices());
        BleGattSession session30 = connectedSession(30L, cb30, gatt30);
        gatt30.events.clear();

        assertNull(session30.writeCharacteristic(SVC_FF00, CHR_FF02, false, new byte[] {9, 8, 7}));
        assertEquals(List.of("write:" + CHR_FF02 + ":type1:len3:sdk30"), gatt30.events);
        assertFalse(session30.isWriteReady());

        session30.handleCharacteristicWrite(0);
        assertTrue(session30.isWriteReady());
        assertEquals(1, cb30.writeReadyCount);
        assertEquals(List.of(0), cb30.writeStatuses);

        // API 33 path with ERROR_GATT_WRITE_REQUEST_BUSY (201) recovery.
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        RecordingCallbacks cb33 = new RecordingCallbacks();
        FakeGattTransport gatt33 = new FakeGattTransport(sampleServices());
        BleGattSession session33 = connectedSession(31L, cb33, gatt33);
        gatt33.events.clear();
        gatt33.writeReturnQueue.add(BleGattSession.ERROR_GATT_WRITE_REQUEST_BUSY);
        gatt33.writeReturnQueue.add(BleGattSession.STATUS_SUCCESS);

        assertNull(session33.writeCharacteristic(SVC_FF00, CHR_FF02, false, new byte[] {42}));
        assertEquals(1, gatt33.events.size());
        assertEquals("write:" + CHR_FF02 + ":type1:len1:sdk33", gatt33.events.get(0));
        assertFalse(session33.isWriteReady());
        assertTrue(cb33.writeStatuses.isEmpty());

        // Callback from stack clearing busy triggers retry of the parked write.
        session33.handleCharacteristicWrite(0);
        assertEquals(2, gatt33.events.size());
        assertEquals("write:" + CHR_FF02 + ":type1:len1:sdk33", gatt33.events.get(1));
        assertFalse(session33.isWriteReady());
        assertTrue(cb33.writeStatuses.isEmpty());

        // Retry completes -> write finishes and writeReady resumes.
        session33.handleCharacteristicWrite(0);
        assertEquals(List.of(0), cb33.writeStatuses);
        assertTrue(session33.isWriteReady());
        assertEquals(1, cb33.writeReadyCount);
    }

    @Test
    void releasedTrackedWriteKeepsGattSlotUntilItsOwnCallback() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        long handle = 32L;
        RecordingCallbacks callbacks = new RecordingCallbacks();
        FakeGattTransport gatt = new FakeGattTransport(sampleServices());
        BleGattSession session = connectedSession(handle, callbacks, gatt);
        ALLBlueBleBridge.registerSessionForTesting(handle, session);
        gatt.events.clear();

        assertEquals(0, BleGattTrackedWrite.submit(handle, 1, SVC_FF00, CHR_FF02, true, new byte[] {1}));
        BleGattTrackedWrite.release(handle, 1);
        assertEquals(BleGattTrackedWrite.PENDING,
                BleGattTrackedWrite.submit(handle, 2, SVC_FF00, CHR_FF02, false, new byte[] {2, 3}));
        assertEquals(List.of("write:" + CHR_FF02 + ":type2:len1:sdk33"), gatt.events);

        session.handleCharacteristicWrite(133);
        assertEquals(0, BleGattTrackedWrite.submit(handle, 2, SVC_FF00, CHR_FF02, false, new byte[] {2, 3}));
        assertEquals(BleGattTrackedWrite.PENDING, BleGattTrackedWrite.await(handle, 2));
        session.handleCharacteristicWrite(5);
        assertEquals(5, BleGattTrackedWrite.await(handle, 2));
        BleGattTrackedWrite.release(handle, 2);
        assertEquals(List.of("write:" + CHR_FF02 + ":type2:len1:sdk33",
                "write:" + CHR_FF02 + ":type1:len2:sdk33"), gatt.events);
        assertTrue(callbacks.writeStatuses.isEmpty());
    }

    @Test
    @SuppressWarnings("deprecation")
    void inboundNotificationsDispatchOncePerApiLevelWithoutDuplicates() {
        RecordingCallbacks cb = new RecordingCallbacks();
        BleGattSession session = new BleGattSession(40L, cb, () -> {});
        BluetoothGattCallback androidCb = session.createAndroidCallback();

        StubCharacteristic chr = new StubCharacteristic(SVC_FF00, CHR_FF01, new byte[] {0x0a, 0x0b});

        // On API 33, invoking both 3-arg and 2-arg overloads delivers only once (3-arg).
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        androidCb.onCharacteristicChanged(null, chr, new byte[] {0x01, 0x02});
        androidCb.onCharacteristicChanged(null, chr);
        assertEquals(1, cb.notifications.size());
        assertArrayEquals(new byte[] {0x01, 0x02}, cb.notifications.get(0));

        // On API 30, invoking both overloads delivers only once (2-arg legacy getValue).
        ALLBlueAndroidHost.setSdkIntForTesting(30);
        androidCb.onCharacteristicChanged(null, chr, new byte[] {0x03, 0x04});
        androidCb.onCharacteristicChanged(null, chr);
        assertEquals(2, cb.notifications.size());
        assertArrayEquals(new byte[] {0x0a, 0x0b}, cb.notifications.get(1));
    }

    @Test
    void disconnectAndCloseAreStrictlyIdempotentOnTimeoutOrError() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        RecordingCallbacks cb = new RecordingCallbacks();
        FakeGattTransport gatt = new FakeGattTransport(sampleServices());
        AtomicInteger removed = new AtomicInteger();
        BleGattSession session = new BleGattSession(50L, cb, removed::incrementAndGet);
        session.attachTransport(gatt);

        // Simulate connect error (GATT status 133).
        session.handleConnectionStateChange(133, BluetoothProfile.STATE_DISCONNECTED);
        assertEquals(1, cb.connectFailedCount);
        assertEquals(List.of("disconnect", "close"), gatt.events);
        assertEquals(1, removed.get());

        // Repeated close() calls and late callbacks must be no-ops.
        session.close();
        session.close();
        session.handleConnectionStateChange(0, BluetoothProfile.STATE_CONNECTED);
        assertEquals(List.of("disconnect", "close"), gatt.events);
        assertEquals(1, removed.get());

        // Simulate connect timeout: caller invokes close() mid-handshake.
        RecordingCallbacks cb2 = new RecordingCallbacks();
        FakeGattTransport gatt2 = new FakeGattTransport(sampleServices());
        BleGattSession session2 = new BleGattSession(51L, cb2, () -> {});
        session2.attachTransport(gatt2);
        session2.handleConnectionStateChange(0, BluetoothProfile.STATE_CONNECTED);
        session2.close();
        session2.close();
        assertEquals(List.of("requestMtu:517", "disconnect", "close"), gatt2.events);
        assertTrue(session2.isClosed());
    }

    @Test
    void preferredMtuAndOneShotReadUseTheGattQueue() {
        RecordingCallbacks callbacks = new RecordingCallbacks();
        FakeGattTransport transport = new FakeGattTransport(sampleServices());
        BleGattSession session = new BleGattSession(70L, callbacks, () -> {}, 185);
        session.attachTransport(transport);
        session.handleConnectionStateChange(0, BluetoothProfile.STATE_CONNECTED);
        assertEquals(List.of("requestMtu:185"), transport.events);
        session.handleMtuChanged(185, 0);
        session.handleServicesDiscovered(0);
        assertNull(session.readCharacteristic(SVC_FF00, CHR_FF02));
        assertEquals("read:" + CHR_FF02, transport.events.get(transport.events.size() - 1));
        session.handleRead(new byte[]{1, 2}, 0);
        assertArrayEquals(new byte[]{1, 2}, callbacks.readValue);
    }

    private static BleGattSession connectedSession(
            long handle, RecordingCallbacks cb, FakeGattTransport gatt) {
        BleGattSession session = new BleGattSession(handle, cb, () -> {});
        session.attachTransport(gatt);
        session.handleConnectionStateChange(0, BluetoothProfile.STATE_CONNECTED);
        session.handleMtuChanged(185, 0);
        session.handleServicesDiscovered(0);
        return session;
    }

    private static List<ServiceSnapshot> sampleServices() {
        return List.of(
                new ServiceSnapshot(
                        SVC_FF00,
                        List.of(
                                new CharacteristicSnapshot(
                                        CHR_FF01, BleGattSession.PROPERTY_NOTIFY),
                                new CharacteristicSnapshot(
                                        CHR_FF02,
                                        BleGattSession.PROPERTY_WRITE_NO_RESPONSE
                                                | BleGattSession.PROPERTY_WRITE | BluetoothGattCharacteristic.PROPERTY_READ),
                                new CharacteristicSnapshot(
                                        CHR_FF03, BleGattSession.PROPERTY_NOTIFY),
                                new CharacteristicSnapshot(
                                        CHR_IND, BleGattSession.PROPERTY_INDICATE))));
    }

    private static final class StubApp extends Application {
        private final Set<String> granted;
        private final Object btService;

        StubApp(Set<String> granted, Object btService) {
            this.granted = granted;
            this.btService = btService;
        }

        @Override
        public Context getApplicationContext() {
            return this;
        }

        @Override
        public int checkPermission(String permission, int pid, int uid) {
            return granted.contains(permission)
                    ? PackageManager.PERMISSION_GRANTED
                    : PackageManager.PERMISSION_DENIED;
        }

        @Override
        public Object getSystemService(String name) {
            return Context.BLUETOOTH_SERVICE.equals(name) ? btService : null;
        }
    }

    private static final class StubCharacteristic extends BluetoothGattCharacteristic {
        private final BluetoothGattService service;
        private final UUID uuid;
        private final byte[] legacyValue;

        StubCharacteristic(String serviceUuid, String charUuid, byte[] legacyValue) {
            super(UUID.fromString(charUuid), PROPERTY_NOTIFY, 0);
            this.uuid = UUID.fromString(charUuid);
            this.legacyValue = legacyValue;
            this.service =
                    new BluetoothGattService(
                            UUID.fromString(serviceUuid), BluetoothGattService.SERVICE_TYPE_PRIMARY) {
                        @Override
                        public UUID getUuid() {
                            return UUID.fromString(serviceUuid);
                        }
                    };
        }

        @Override
        public UUID getUuid() {
            return uuid;
        }

        @Override
        public BluetoothGattService getService() {
            return service;
        }

        @Override
        @SuppressWarnings("deprecation")
        public byte[] getValue() {
            return legacyValue;
        }
    }

    private static final class FakeGattTransport implements BleGattTransport {
        final List<String> events = new ArrayList<>();
        final Deque<Integer> writeReturnQueue = new ArrayDeque<>();
        final List<ServiceSnapshot> services;
        boolean failRequestMtu;

        FakeGattTransport(List<ServiceSnapshot> services) {
            this.services = services;
        }

        @Override
        public boolean requestMtu(int mtu) {
            events.add("requestMtu:" + mtu);
            return !failRequestMtu;
        }

        @Override
        public boolean discoverServices() {
            events.add("discoverServices");
            return true;
        }

        @Override
        public List<ServiceSnapshot> getDiscoveredServices() {
            return services;
        }

        @Override
        public int enableCccd(String serviceUuid, String charUuid, byte[] cccdValue, int sdkInt) {
            String hex = String.format("%02x%02x", cccdValue[0] & 0xff, cccdValue[1] & 0xff);
            events.add("cccd:" + charUuid + ":" + hex + ":sdk" + sdkInt);
            return BleGattSession.STATUS_SUCCESS;
        }

        @Override
        public int writeCharacteristic(
                String serviceUuid, String charUuid, int writeType, byte[] payload, int sdkInt) {
            events.add(
                    "write:" + charUuid + ":type" + writeType + ":len" + payload.length + ":sdk" + sdkInt);
            return writeReturnQueue.isEmpty()
                    ? BleGattSession.STATUS_SUCCESS
                    : writeReturnQueue.removeFirst();
        }

        @Override
        public boolean readCharacteristic(String service, String characteristic) {
            events.add("read:" + characteristic);
            return true;
        }

        @Override
        public boolean readRemoteRssi() {
            events.add("readRssi");
            return true;
        }

        @Override
        public void disconnect() {
            events.add("disconnect");
        }

        @Override
        public void close() {
            events.add("close");
        }
    }

    private static final class RecordingCallbacks implements BleGattTransport.SessionCallbacks {
        byte[] readValue;
        public void onRead(long handle, byte[] value, int status) { readValue = value; }
        int connectedCount;
        int connectedMtu;
        int connectFailedCount;
        int disconnectedCount;
        int writeReadyCount;
        final List<String> subscribed = new ArrayList<>();
        final List<Integer> writeStatuses = new ArrayList<>();
        final List<byte[]> notifications = new ArrayList<>();

        @Override
        public void onConnected(
                long connHandle,
                int mtu,
                String[] serviceUuids,
                int[] serviceCharCounts,
                String[] charUuids,
                int[] charProperties) {
            connectedCount++;
            connectedMtu = mtu;
        }

        @Override
        public void onConnectFailed(long connHandle, int errorCode, String message) {
            connectFailedCount++;
        }

        @Override
        public void onDisconnected(long connHandle, int status) {
            disconnectedCount++;
        }

        @Override
        public void onMtuChanged(long connHandle, int mtu) {}

        @Override
        public void onSubscribeComplete(
                long connHandle, String serviceUuid, String charUuid, int status) {
            subscribed.add(charUuid + ":" + status);
        }

        @Override
        public void onNotification(
                long connHandle, String serviceUuid, String charUuid, byte[] value) {
            notifications.add(Arrays.copyOf(value, value.length));
        }

        @Override
        public void onWriteComplete(long connHandle, int status) {
            writeStatuses.add(status);
        }

        @Override
        public void onWriteReady(long connHandle) {
            writeReadyCount++;
        }

        @Override
        public void onRssiRead(long connHandle, int rssi, int status) {}
    }
}
