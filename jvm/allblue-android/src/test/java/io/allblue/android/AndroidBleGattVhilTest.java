package io.allblue.android;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import android.app.Application;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothGatt;
import android.content.pm.PackageManager;
import static org.robolectric.Shadows.shadowOf;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothProfile;
import android.os.Build;
import androidx.test.core.app.ApplicationProvider;
import io.allblue.android.BleGattTransport.AndroidGattTransport;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Deque;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.Implementation;
import org.robolectric.annotation.Implements;
import org.robolectric.shadow.api.Shadow;
import org.robolectric.util.ReflectionHelpers;

/**
 * Robolectric vHIL tests exercising {@link AndroidGattTransport} and {@link BleGattSession}
 * against a real shadowed {@link BluetoothGatt} instance on API 30 and API 34.
 */
@RunWith(AllBlueRobolectricRunner.class)
public class AndroidBleGattVhilTest {

    private static final UUID SVC_FF00 = UUID.fromString("0000ff00-0000-1000-8000-00805f9b34fb");
    private static final UUID CHR_FF01 = UUID.fromString("0000ff01-0000-1000-8000-00805f9b34fb");
    private static final UUID CHR_FF02 = UUID.fromString("0000ff02-0000-1000-8000-00805f9b34fb");
    private static final UUID CHR_FF03 = UUID.fromString("0000ff03-0000-1000-8000-00805f9b34fb");

    @Before
    public void setUp() {
        ALLBlueAndroid.resetForTesting();
        ALLBlueAndroid.init(ApplicationProvider.getApplicationContext());
    }

    @After
    public void tearDown() {
        ALLBlueAndroid.resetForTesting();
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void passiveStateTracksAdapterWithoutStartingScan() {
        Application app = ApplicationProvider.getApplicationContext();
        shadowOf(app.getPackageManager()).setSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE, true);
        shadowOf(app).denyPermissions(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);
        assertEquals(3, ALLBlueBleBridge.adapterState());
        shadowOf(app).grantPermissions(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);
        BluetoothAdapter adapter = ALLBlueAndroidHost.getBluetoothAdapter();
        shadowOf(adapter).setState(BluetoothAdapter.STATE_OFF);
        assertEquals(2, ALLBlueBleBridge.adapterState());
        shadowOf(adapter).setState(BluetoothAdapter.STATE_ON);
        assertEquals(1, ALLBlueBleBridge.adapterState());
    }

    @Test
    @Config(
            sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE,
            shadows = {ShadowRecordingBluetoothGatt.class})
    public void api34SingleFlightQueueSerializesFf03BeforeFf01AndUsesApi33Overloads() {
        BluetoothGatt gatt = newShadowedGatt();
        ShadowRecordingBluetoothGatt shadowGatt = Shadow.extract(gatt);
        shadowGatt.services = buildFf00Services();

        RecordingCallbacks cb = new RecordingCallbacks();
        BleGattSession session = new BleGattSession(100L, cb, () -> {});
        session.attachTransport(new AndroidGattTransport(gatt));
        BluetoothGattCallback callback = session.createAndroidCallback();

        // Connect -> requestMtu(517) -> discoverServices -> connected
        callback.onConnectionStateChange(gatt, 0, BluetoothProfile.STATE_CONNECTED);
        assertEquals(List.of("requestMtu:517"), shadowGatt.ops);

        callback.onMtuChanged(gatt, 247, 0);
        assertEquals(List.of("requestMtu:517", "discoverServices"), shadowGatt.ops);

        callback.onServicesDiscovered(gatt, 0);
        assertEquals(1, cb.connectedCount);
        assertEquals(247, cb.connectedMtu);
        assertTrue(session.isWriteReady());
        shadowGatt.ops.clear();

        // Enqueue FF03 CCCD, FF01 CCCD, and two writes rapidly.
        assertNull(session.enableNotifications(SVC_FF00.toString(), CHR_FF03.toString()));
        assertNull(session.enableNotifications(SVC_FF00.toString(), CHR_FF01.toString()));
        assertNull(
                session.writeCharacteristic(
                        SVC_FF00.toString(), CHR_FF02.toString(), false, new byte[] {0x1B, 0x40}));
        assertNull(
                session.writeCharacteristic(
                        SVC_FF00.toString(), CHR_FF02.toString(), true, new byte[] {0x0A}));

        // Strictly single in-flight: only FF03 CCCD via API 33+ writeDescriptor(desc, value).
        assertEquals(
                List.of(
                        "setNotify:" + CHR_FF03 + ":true",
                        "writeDescriptor33:" + CHR_FF03 + ":0100"),
                shadowGatt.ops);
        assertFalse(session.isWriteReady());

        // Completing FF03 dispatches FF01 CCCD (strictly FF03 before FF01).
        BluetoothGattDescriptor ff03Cccd =
                shadowGatt.findCharacteristic(SVC_FF00, CHR_FF03).getDescriptor(BleGattSession.CCCD_UUID);
        callback.onDescriptorWrite(gatt, ff03Cccd, 0);
        assertEquals(List.of(CHR_FF03 + ":0"), cb.subscribed);
        assertEquals(
                List.of(
                        "setNotify:" + CHR_FF03 + ":true",
                        "writeDescriptor33:" + CHR_FF03 + ":0100",
                        "setNotify:" + CHR_FF01 + ":true",
                        "writeDescriptor33:" + CHR_FF01 + ":0100"),
                shadowGatt.ops);

        // Completing FF01 dispatches first write via API 33+ writeCharacteristic(chr, bytes, type).
        BluetoothGattDescriptor ff01Cccd =
                shadowGatt.findCharacteristic(SVC_FF00, CHR_FF01).getDescriptor(BleGattSession.CCCD_UUID);
        callback.onDescriptorWrite(gatt, ff01Cccd, 0);
        assertEquals(5, shadowGatt.ops.size());
        assertEquals("writeChar33:" + CHR_FF02 + ":type1:len2", shadowGatt.ops.get(4));
        assertEquals(1, shadowGatt.maxConcurrentInFlight);

        // Completing first write dispatches second write; queue becomes ready only after second.
        BluetoothGattCharacteristic ff02 = shadowGatt.findCharacteristic(SVC_FF00, CHR_FF02);
        callback.onCharacteristicWrite(gatt, ff02, 0);
        assertEquals(6, shadowGatt.ops.size());
        assertEquals("writeChar33:" + CHR_FF02 + ":type2:len1", shadowGatt.ops.get(5));
        assertFalse(session.isWriteReady());

        callback.onCharacteristicWrite(gatt, ff02, 0);
        assertTrue(session.isWriteReady());
        assertEquals(List.of(0, 0), cb.writeStatuses);
        assertEquals(1, cb.writeReadyCount);

        // API 33+ ERROR_GATT_WRITE_REQUEST_BUSY (201) retries cleanly upon callback.
        shadowGatt.ops.clear();
        shadowGatt.write33ReturnQueue.add(BleGattSession.ERROR_GATT_WRITE_REQUEST_BUSY);
        shadowGatt.write33ReturnQueue.add(BleGattSession.STATUS_SUCCESS);
        assertNull(
                session.writeCharacteristic(
                        SVC_FF00.toString(), CHR_FF02.toString(), false, new byte[] {0x7F}));
        assertEquals(List.of("writeChar33:" + CHR_FF02 + ":type1:len1"), shadowGatt.ops);
        assertFalse(session.isWriteReady());

        callback.onCharacteristicWrite(gatt, ff02, 0);
        assertEquals(2, shadowGatt.ops.size());
        callback.onCharacteristicWrite(gatt, ff02, 0);
        assertTrue(session.isWriteReady());
        assertEquals(3, cb.writeStatuses.size());

        // API 33+ inbound notification delivers once even if both overloads are invoked.
        BluetoothGattCharacteristic ff01 = shadowGatt.findCharacteristic(SVC_FF00, CHR_FF01);
        callback.onCharacteristicChanged(gatt, ff01, new byte[] {0x05, 0x06});
        assertEquals(1, cb.notifications.size());
        assertArrayEquals(new byte[] {0x05, 0x06}, cb.notifications.get(0));
    }

    @Test
    @Config(
            sdk = Build.VERSION_CODES.R,
            shadows = {ShadowRecordingBluetoothGatt.class})
    public void api30UsesLegacyDescriptorAndCharacteristicOverloadsAndClosesOnceOnError() {
        BluetoothGatt gatt = newShadowedGatt();
        ShadowRecordingBluetoothGatt shadowGatt = Shadow.extract(gatt);
        shadowGatt.services = buildFf00Services();

        RecordingCallbacks cb = new RecordingCallbacks();
        AtomicInteger cleanupCount = new AtomicInteger();
        BleGattSession session = new BleGattSession(101L, cb, cleanupCount::incrementAndGet);
        session.attachTransport(new AndroidGattTransport(gatt));
        BluetoothGattCallback callback = session.createAndroidCallback();

        callback.onConnectionStateChange(gatt, 0, BluetoothProfile.STATE_CONNECTED);
        callback.onMtuChanged(gatt, 185, 0);
        callback.onServicesDiscovered(gatt, 0);
        shadowGatt.ops.clear();

        assertNull(session.enableNotifications(SVC_FF00.toString(), CHR_FF03.toString()));
        assertEquals(
                List.of(
                        "setNotify:" + CHR_FF03 + ":true",
                        "writeDescriptorLegacy:" + CHR_FF03),
                shadowGatt.ops);
        callback.onDescriptorWrite(
                gatt,
                shadowGatt.findCharacteristic(SVC_FF00, CHR_FF03).getDescriptor(BleGattSession.CCCD_UUID),
                0);

        assertNull(
                session.writeCharacteristic(
                        SVC_FF00.toString(), CHR_FF02.toString(), false, new byte[] {1, 2, 3}));
        assertEquals("writeCharLegacy:" + CHR_FF02 + ":type1:len3", shadowGatt.ops.get(2));
        callback.onCharacteristicWrite(gatt, shadowGatt.findCharacteristic(SVC_FF00, CHR_FF02), 0);

        // Simulate abrupt GATT error (status 133): must call disconnect() + close() once.
        callback.onConnectionStateChange(gatt, 133, BluetoothProfile.STATE_DISCONNECTED);
        assertEquals(1, shadowGatt.disconnectCalls);
        assertEquals(1, shadowGatt.closeCalls);
        assertEquals(1, cleanupCount.get());
        assertEquals(1, cb.disconnectedCount);

        // Repeated close calls must be idempotent with zero duplicate gatt.close().
        session.close();
        session.close();
        assertEquals(1, shadowGatt.disconnectCalls);
        assertEquals(1, shadowGatt.closeCalls);
    }

    private static BluetoothGatt newShadowedGatt() {
        return ReflectionHelpers.callConstructor(BluetoothGatt.class);
    }

    private static List<BluetoothGattService> buildFf00Services() {
        BluetoothGattService svc =
                new BluetoothGattService(SVC_FF00, BluetoothGattService.SERVICE_TYPE_PRIMARY);
        BluetoothGattCharacteristic ff01 =
                new BluetoothGattCharacteristic(
                        CHR_FF01, BluetoothGattCharacteristic.PROPERTY_NOTIFY, 0);
        ff01.addDescriptor(
                new BluetoothGattDescriptor(
                        BleGattSession.CCCD_UUID, BluetoothGattDescriptor.PERMISSION_WRITE));

        BluetoothGattCharacteristic ff02 =
                new BluetoothGattCharacteristic(
                        CHR_FF02,
                        BluetoothGattCharacteristic.PROPERTY_WRITE
                                | BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE,
                        BluetoothGattCharacteristic.PERMISSION_WRITE);

        BluetoothGattCharacteristic ff03 =
                new BluetoothGattCharacteristic(
                        CHR_FF03, BluetoothGattCharacteristic.PROPERTY_NOTIFY, 0);
        ff03.addDescriptor(
                new BluetoothGattDescriptor(
                        BleGattSession.CCCD_UUID, BluetoothGattDescriptor.PERMISSION_WRITE));

        svc.addCharacteristic(ff01);
        svc.addCharacteristic(ff02);
        svc.addCharacteristic(ff03);
        return List.of(svc);
    }

    /** Custom Robolectric shadow recording exact API <33 vs API 33+ BluetoothGatt dispatch. */
    @Implements(BluetoothGatt.class)
    public static class ShadowRecordingBluetoothGatt {
        final List<String> ops = new ArrayList<>();
        final Deque<Integer> write33ReturnQueue = new ArrayDeque<>();
        List<BluetoothGattService> services = new ArrayList<>();
        int disconnectCalls;
        int closeCalls;
        int currentInFlight;
        int maxConcurrentInFlight;

        BluetoothGattCharacteristic findCharacteristic(UUID serviceUuid, UUID charUuid) {
            BluetoothGattService svc = getService(serviceUuid);
            return svc != null ? svc.getCharacteristic(charUuid) : null;
        }

        @Implementation
        protected boolean requestMtu(int mtu) {
            ops.add("requestMtu:" + mtu);
            return true;
        }

        @Implementation
        protected boolean discoverServices() {
            ops.add("discoverServices");
            return true;
        }

        @Implementation
        protected List<BluetoothGattService> getServices() {
            return services;
        }

        @Implementation
        protected BluetoothGattService getService(UUID uuid) {
            for (BluetoothGattService svc : services) {
                if (svc.getUuid().equals(uuid)) {
                    return svc;
                }
            }
            return null;
        }

        @Implementation
        protected boolean setCharacteristicNotification(
                BluetoothGattCharacteristic characteristic, boolean enable) {
            ops.add("setNotify:" + characteristic.getUuid() + ":" + enable);
            return true;
        }

        @Implementation
        protected int writeDescriptor(BluetoothGattDescriptor descriptor, byte[] value) {
            trackInFlight();
            String hex = String.format("%02x%02x", value[0] & 0xff, value[1] & 0xff);
            ops.add("writeDescriptor33:" + descriptor.getCharacteristic().getUuid() + ":" + hex);
            currentInFlight--;
            return BleGattSession.STATUS_SUCCESS;
        }

        @Implementation
        protected boolean writeDescriptor(BluetoothGattDescriptor descriptor) {
            trackInFlight();
            ops.add("writeDescriptorLegacy:" + descriptor.getCharacteristic().getUuid());
            currentInFlight--;
            return true;
        }

        @Implementation
        protected int writeCharacteristic(
                BluetoothGattCharacteristic characteristic, byte[] value, int writeType) {
            trackInFlight();
            ops.add(
                    "writeChar33:"
                            + characteristic.getUuid()
                            + ":type"
                            + writeType
                            + ":len"
                            + value.length);
            currentInFlight--;
            return write33ReturnQueue.isEmpty()
                    ? BleGattSession.STATUS_SUCCESS
                    : write33ReturnQueue.removeFirst();
        }

        @Implementation
        @SuppressWarnings("deprecation")
        protected boolean writeCharacteristic(BluetoothGattCharacteristic characteristic) {
            trackInFlight();
            byte[] val = characteristic.getValue();
            ops.add(
                    "writeCharLegacy:"
                            + characteristic.getUuid()
                            + ":type"
                            + characteristic.getWriteType()
                            + ":len"
                            + (val != null ? val.length : 0));
            currentInFlight--;
            return true;
        }

        @Implementation
        protected void disconnect() {
            disconnectCalls++;
        }

        @Implementation
        protected void close() {
            closeCalls++;
        }

        private void trackInFlight() {
            currentInFlight++;
            if (currentInFlight > maxConcurrentInFlight) {
                maxConcurrentInFlight = currentInFlight;
            }
        }
    }

    private static final class RecordingCallbacks implements BleGattTransport.SessionCallbacks {
        int connectedCount;
        int connectedMtu;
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
        public void onConnectFailed(long connHandle, int errorCode, String message) {}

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
