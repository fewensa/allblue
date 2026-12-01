package io.allblue.android;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import android.app.Application;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import io.allblue.android.ClassicRfcommTransport.AdapterHandle;
import io.allblue.android.ClassicRfcommTransport.DeviceRecord;
import io.allblue.android.ClassicRfcommTransport.RemoteDeviceHandle;
import io.allblue.android.ClassicRfcommTransport.SocketHandle;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PipedInputStream;
import java.io.PipedOutputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

class ALLBlueClassicBridgeTest {

    @BeforeEach
    void setUp() {
        ALLBlueClassicBridge.resetForTesting();
        ALLBlueAndroidHost.resetForTesting();
    }

    @AfterEach
    void tearDown() {
        ALLBlueClassicBridge.resetForTesting();
        ALLBlueAndroidHost.resetForTesting();
    }

    @Test
    void preflightAndAdapterChecksReturnStructuredErrors() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);

        // Uninitialized host returns ERR_PERMISSION (-3).
        String[] bonded = ALLBlueClassicBridge.getBondedDevices();
        assertEquals(1, bonded.length);
        assertTrue(bonded[0].startsWith("-3:"), bonded[0]);

        String connErr =
                ALLBlueClassicBridge.connect(1L, "AA:BB:CC:DD:EE:FF", null, true, 1000L);
        assertNotNull(connErr);
        assertTrue(connErr.startsWith("-3:"), connErr);

        // Permissions granted, disabled adapter -> ERR_IO (-9).
        StubApp app =
                new StubApp(
                        Set.of(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT));
        ALLBlueAndroidHost.initialize(app);
        FakeAdapter adapter = new FakeAdapter();
        adapter.enabled = false;
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);

        String[] disabled = ALLBlueClassicBridge.getBondedDevices();
        assertTrue(disabled[0].startsWith("-9:"), disabled[0]);

        String discoverErr = ALLBlueClassicBridge.startDiscovery(2L);
        assertNotNull(discoverErr);
        assertTrue(discoverErr.startsWith("-9:"), discoverErr);

        // Null adapter -> ERR_UNSUPPORTED (-7).
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> null);
        String[] unsupported = ALLBlueClassicBridge.getBondedDevices();
        assertTrue(unsupported[0].startsWith("-7:"), unsupported[0]);
    }

    @Test
    void bondedSnapshotFiltersOutLeOnlyDevicesAndPreservesUuids() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        ALLBlueAndroidHost.initialize(
                new StubApp(Set.of(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT)));

        FakeAdapter adapter = new FakeAdapter();
        adapter.bonded.add(
                new DeviceRecord(
                        "11:22:33:44:55:66",
                        "ReceiptPrinter",
                        BluetoothDevice.DEVICE_TYPE_CLASSIC,
                        new String[] {ALLBlueClassicBridge.SPP_STANDARD_UUID_STRING}));
        adapter.bonded.add(
                new DeviceRecord(
                        "77:88:99:AA:BB:CC",
                        "BleBeacon",
                        BluetoothDevice.DEVICE_TYPE_LE,
                        new String[0]));
        adapter.bonded.add(
                new DeviceRecord(
                        "AA:BB:CC:DD:EE:FF",
                        "DualTerminal",
                        BluetoothDevice.DEVICE_TYPE_DUAL,
                        new String[] {
                            ALLBlueClassicBridge.SPP_STANDARD_UUID_STRING,
                            "0000110a-0000-1000-8000-00805f9b34fb"
                        }));
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);

        String[] result = ALLBlueClassicBridge.getBondedDevices();
        assertEquals("", result[0]);
        assertEquals(7, result.length);
        assertEquals("11:22:33:44:55:66", result[1]);
        assertEquals("ReceiptPrinter", result[2]);
        assertEquals(ALLBlueClassicBridge.SPP_STANDARD_UUID_STRING, result[3]);
        assertEquals("AA:BB:CC:DD:EE:FF", result[4]);
        assertEquals("DualTerminal", result[5]);
        assertEquals(
                ALLBlueClassicBridge.SPP_STANDARD_UUID_STRING
                        + ",0000110a-0000-1000-8000-00805f9b34fb",
                result[6]);
    }

    @Test
    void discoveryRegistersUnexportedReceiverAndCancelsOnStop() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        StubApp app =
                new StubApp(
                        Set.of(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT));
        ALLBlueAndroidHost.initialize(app);

        FakeAdapter adapter = new FakeAdapter();
        RecordingCallbacks callbacks = new RecordingCallbacks();
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);
        ALLBlueClassicBridge.setCallbacksForTesting(callbacks);

        assertNull(ALLBlueClassicBridge.startDiscovery(10L));
        assertEquals(1, app.registeredReceivers.size());
        assertEquals(Context.RECEIVER_NOT_EXPORTED, app.lastRegisterFlags.get());
        assertEquals(List.of("startDiscovery"), adapter.events);

        // Simulate ACTION_DISCOVERY_FINISHED broadcast.
        app.registeredReceivers
                .get(0)
                .onReceive(app, new StubIntent(BluetoothAdapter.ACTION_DISCOVERY_FINISHED));
        assertEquals(1, callbacks.discoveryFinishedCount.get());

        // Stop discovery unregisters receiver and invokes cancelDiscovery idempotently.
        ALLBlueClassicBridge.stopDiscovery(10L);
        ALLBlueClassicBridge.stopDiscovery(10L);
        assertEquals(1, app.unregisteredCount.get());
        assertEquals(List.of("startDiscovery", "cancelDiscovery"), adapter.events);
    }

    @Test
    void connectInvokesCancelDiscoveryStrictlyBeforeSocketConnectAndSupportsSecureModes()
            throws Exception {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        StubApp app =
                new StubApp(
                        Set.of(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT));
        ALLBlueAndroidHost.initialize(app);

        FakeAdapter adapter = new FakeAdapter();
        RecordingCallbacks callbacks = new RecordingCallbacks();
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);
        ALLBlueClassicBridge.setCallbacksForTesting(callbacks);

        // Secure connection with default SPP UUID.
        assertNull(ALLBlueClassicBridge.connect(20L, "11:22:33:44:55:66", "", true, 1000L));
        assertEquals(
                List.of(
                        "getRemoteDevice:11:22:33:44:55:66",
                        "cancelDiscovery",
                        "createSecure:" + ALLBlueClassicBridge.SPP_STANDARD_UUID,
                        "socketConnect"),
                adapter.events);
        ALLBlueClassicBridge.closeConnection(20L);
        assertTrue(callbacks.disconnectedLatch.await(2, TimeUnit.SECONDS));

        // Insecure connection with custom UUID.
        adapter.events.clear();
        String customUuid = "12345678-1234-1234-1234-1234567890ab";
        assertNull(
                ALLBlueClassicBridge.connect(21L, "11:22:33:44:55:66", customUuid, false, 1000L));
        assertEquals(
                List.of(
                        "getRemoteDevice:11:22:33:44:55:66",
                        "cancelDiscovery",
                        "createInsecure:" + UUID.fromString(customUuid),
                        "socketConnect"),
                adapter.events);
        ALLBlueClassicBridge.closeConnection(21L);
    }

    @Test
    void connectSkipsCancelDiscoveryWhenScanPermissionMissingOnApi31Plus() throws Exception {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        // Only BLUETOOTH_CONNECT granted; BLUETOOTH_SCAN denied.
        ALLBlueAndroidHost.initialize(
                new StubApp(Set.of(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT)));

        FakeAdapter adapter = new FakeAdapter();
        RecordingCallbacks callbacks = new RecordingCallbacks();
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);
        ALLBlueClassicBridge.setCallbacksForTesting(callbacks);

        assertNull(ALLBlueClassicBridge.connect(30L, "AA:BB:CC:DD:EE:FF", null, true, 1000L));
        assertEquals(
                List.of(
                        "getRemoteDevice:AA:BB:CC:DD:EE:FF",
                        "createSecure:" + ALLBlueClassicBridge.SPP_STANDARD_UUID,
                        "socketConnect"),
                adapter.events);
        ALLBlueClassicBridge.closeConnection(30L);
        assertTrue(callbacks.disconnectedLatch.await(2, TimeUnit.SECONDS));
    }

    @Test
    void rfcommReaderLoopStreamsDataAndCloseUnblocksReadCleanly() throws Exception {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        ALLBlueAndroidHost.initialize(
                new StubApp(
                        Set.of(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT)));

        FakeAdapter adapter = new FakeAdapter();
        RecordingCallbacks callbacks = new RecordingCallbacks();
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);
        ALLBlueClassicBridge.setCallbacksForTesting(callbacks);

        assertNull(ALLBlueClassicBridge.connect(40L, "11:22:33:44:55:66", null, true, 1000L));
        FakeSocket socket = adapter.lastSocket;
        assertNotNull(socket);

        // Outbound write forwards bytes to OutputStream.
        byte[] outbound = new byte[] {0x1b, 0x40, 0x41};
        assertEquals(outbound.length, ALLBlueClassicBridge.write(40L, outbound));
        assertArrayEquals(outbound, socket.writtenBytes());

        // Inbound stream bytes arrive on dedicated daemon thread "allblue-rfcomm-rx".
        byte[] inbound = new byte[] {0x10, 0x04, 0x01, 0x7f};
        socket.pushInbound(inbound);
        assertTrue(callbacks.dataLatch.await(2, TimeUnit.SECONDS));
        assertArrayEquals(inbound, callbacks.receivedBytes());
        assertEquals(ALLBlueClassicBridge.RX_THREAD_NAME, callbacks.rxThreadName.get());
        assertTrue(callbacks.rxThreadDaemon.get());

        // Closing socket immediately unblocks InputStream.read and fires disconnect once.
        ALLBlueClassicBridge.closeConnection(40L);
        ALLBlueClassicBridge.closeConnection(40L);
        assertTrue(callbacks.disconnectedLatch.await(2, TimeUnit.SECONDS));
        assertEquals(1, callbacks.disconnectCount.get());
        assertEquals(0, callbacks.lastDisconnectCode.get());
        assertEquals(ALLBlueClassicBridge.ERR_DISCONNECTED, ALLBlueClassicBridge.write(40L, outbound));
    }

    @Test
    void connectTimeoutClosesSocketAndReturnsTimeoutError() {
        ALLBlueAndroidHost.setSdkIntForTesting(33);
        ALLBlueAndroidHost.initialize(
                new StubApp(
                        Set.of(
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT)));

        FakeAdapter adapter = new FakeAdapter();
        adapter.stallConnectUntilClose = true;
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);

        String err = ALLBlueClassicBridge.connect(50L, "11:22:33:44:55:66", null, true, 80L);
        assertNotNull(err);
        assertTrue(err.startsWith("-4:"), err);
        assertTrue(adapter.lastSocket.closed.get());
    }

    private static final class StubApp extends Application {
        private final Set<String> granted;
        final List<BroadcastReceiver> registeredReceivers = new ArrayList<>();
        final AtomicInteger lastRegisterFlags = new AtomicInteger(-1);
        final AtomicInteger unregisteredCount = new AtomicInteger(0);

        StubApp(Set<String> granted) {
            this.granted = granted;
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
        public Intent registerReceiver(BroadcastReceiver receiver, IntentFilter filter) {
            registeredReceivers.add(receiver);
            return null;
        }

        @Override
        public Intent registerReceiver(BroadcastReceiver receiver, IntentFilter filter, int flags) {
            lastRegisterFlags.set(flags);
            registeredReceivers.add(receiver);
            return null;
        }

        @Override
        public void unregisterReceiver(BroadcastReceiver receiver) {
            unregisteredCount.incrementAndGet();
        }
    }

    private static final class StubIntent extends Intent {
        private final String action;

        StubIntent(String action) {
            this.action = action;
        }

        @Override
        public String getAction() {
            return action;
        }
    }

    private static final class FakeAdapter implements AdapterHandle {
        boolean enabled = true;
        boolean stallConnectUntilClose;
        final List<DeviceRecord> bonded = new ArrayList<>();
        final List<String> events = new CopyOnWriteArrayList<>();
        volatile FakeSocket lastSocket;

        @Override
        public boolean isEnabled() {
            return enabled;
        }

        @Override
        public List<DeviceRecord> getBondedDevices() {
            return Collections.unmodifiableList(bonded);
        }

        @Override
        public boolean startDiscovery() {
            events.add("startDiscovery");
            return true;
        }

        @Override
        public void cancelDiscovery() {
            events.add("cancelDiscovery");
        }

        @Override
        public RemoteDeviceHandle getRemoteDevice(String address) {
            events.add("getRemoteDevice:" + address);
            return new RemoteDeviceHandle() {
                @Override
                public SocketHandle createRfcommSocketToServiceRecord(UUID uuid)
                        throws IOException {
                    events.add("createSecure:" + uuid);
                    lastSocket = new FakeSocket(events, stallConnectUntilClose);
                    return lastSocket;
                }

                @Override
                public SocketHandle createInsecureRfcommSocketToServiceRecord(UUID uuid)
                        throws IOException {
                    events.add("createInsecure:" + uuid);
                    lastSocket = new FakeSocket(events, stallConnectUntilClose);
                    return lastSocket;
                }
            };
        }
    }

    private static final class FakeSocket implements SocketHandle {
        private final List<String> events;
        private final boolean stallConnect;
        private final CountDownLatch closeLatch = new CountDownLatch(1);
        private final PipedInputStream rxIn = new PipedInputStream(4096);
        private final PipedOutputStream rxFeed;
        private final ByteArrayOutputStream txOut = new ByteArrayOutputStream();
        final AtomicBoolean closed = new AtomicBoolean(false);

        FakeSocket(List<String> events, boolean stallConnect) throws IOException {
            this.events = events;
            this.stallConnect = stallConnect;
            this.rxFeed = new PipedOutputStream(rxIn);
        }

        void pushInbound(byte[] bytes) throws IOException {
            rxFeed.write(bytes);
            rxFeed.flush();
        }

        byte[] writtenBytes() {
            return txOut.toByteArray();
        }

        @Override
        public void connect() throws IOException {
            events.add("socketConnect");
            if (stallConnect) {
                try {
                    closeLatch.await(5, TimeUnit.SECONDS);
                } catch (InterruptedException ex) {
                    Thread.currentThread().interrupt();
                }
                throw new IOException("Socket closed");
            }
        }

        @Override
        public InputStream getInputStream() {
            return rxIn;
        }

        @Override
        public OutputStream getOutputStream() {
            return txOut;
        }

        @Override
        public void close() throws IOException {
            if (closed.compareAndSet(false, true)) {
                closeLatch.countDown();
                try {
                    rxFeed.close();
                } catch (IOException ignored) {
                    // Ignore pipe teardown error.
                }
                rxIn.close();
            }
        }
    }

    private static final class RecordingCallbacks implements ALLBlueClassicBridge.NativeCallbacks {
        final AtomicInteger discoveryFinishedCount = new AtomicInteger();
        final AtomicInteger disconnectCount = new AtomicInteger();
        final AtomicInteger lastDisconnectCode = new AtomicInteger(-999);
        final CountDownLatch dataLatch = new CountDownLatch(1);
        final CountDownLatch disconnectedLatch = new CountDownLatch(1);
        final AtomicReference<String> rxThreadName = new AtomicReference<>();
        final AtomicBoolean rxThreadDaemon = new AtomicBoolean();
        private final ByteArrayOutputStream rxBuffer = new ByteArrayOutputStream();

        byte[] receivedBytes() {
            synchronized (rxBuffer) {
                return rxBuffer.toByteArray();
            }
        }

        @Override
        public void onClassicDeviceFound(
                long scanHandle,
                String address,
                String name,
                boolean bonded,
                boolean hasRssi,
                int rssi,
                String[] uuids) {}

        @Override
        public void onClassicDiscoveryFinished(long scanHandle) {
            discoveryFinishedCount.incrementAndGet();
        }

        @Override
        public void onClassicData(long connHandle, byte[] data, int length) {
            rxThreadName.set(Thread.currentThread().getName());
            rxThreadDaemon.set(Thread.currentThread().isDaemon());
            synchronized (rxBuffer) {
                rxBuffer.write(data, 0, length);
            }
            dataLatch.countDown();
        }

        @Override
        public void onClassicDisconnected(long connHandle, int errorCode, String message) {
            lastDisconnectCode.set(errorCode);
            disconnectCount.incrementAndGet();
            disconnectedLatch.countDown();
        }
    }
}
