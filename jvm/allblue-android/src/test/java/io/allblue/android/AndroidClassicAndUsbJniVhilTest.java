package io.allblue.android;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.robolectric.Shadows.shadowOf;

import android.app.Application;
import android.app.PendingIntent;
import android.content.Intent;
import android.hardware.usb.UsbManager;
import android.os.Build;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import androidx.test.core.app.ApplicationProvider;
import io.allblue.android.ClassicRfcommTransport.AdapterHandle;
import io.allblue.android.ClassicRfcommTransport.DeviceRecord;
import io.allblue.android.ClassicRfcommTransport.RemoteDeviceHandle;
import io.allblue.android.ClassicRfcommTransport.SocketHandle;
import io.allblue.core.ALLBlueChannel;
import io.allblue.core.ConnectionState;
import io.allblue.core.CustomFlowConfig;
import io.allblue.core.FlowDecision;
import io.allblue.core.Transport;
import io.allblue.core.WatchSubscription;
import io.allblue.core.WriteMode;
import io.allblue.java.TestAndroidLoopback;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PipedInputStream;
import java.io.PipedOutputStream;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowPendingIntent;

/**
 * Robolectric + real host {@code liballblue.so} JNI vHIL tests verifying:
 * <ul>
 *   <li>Classic {@code cancelDiscovery()} before RFCOMM {@code connect()} and secure/insecure fallback;</li>
 *   <li>Android 14+ explicit-package {@code FLAG_MUTABLE} {@link PendingIntent} and USB FD dup/close lifecycle;</li>
 *   <li>Real native {@code liballblue.so} JNI loopback under {@code -Xcheck:jni} inside Robolectric.</li>
 * </ul>
 */
@RunWith(AllBlueRobolectricRunner.class)
public class AndroidClassicAndUsbJniVhilTest {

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
    public void observationDoesNotRequireScanPermissionOrStartDiscovery() throws Exception {
        BlockingQueue<Boolean> states = new LinkedBlockingQueue<>();
        try (WatchSubscription watch = ALLBlueAndroid.watchDiscoveryState(Transport.NET, states::add)) {
            assertEquals(Boolean.FALSE, states.poll(3, TimeUnit.SECONDS));
            assertFalse(ALLBlueAndroid.isDiscovering(Transport.NET));
        }
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void classicCancelDiscoveryPrecedesConnectAndSupportsInsecureFallback() throws Exception {
        Application app = ApplicationProvider.getApplicationContext();
        shadowOf(app)
                .grantPermissions(
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                        ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);

        FakeClassicAdapter adapter = new FakeClassicAdapter();
        adapter.failSecureConnect = true;
        RecordingClassicCallbacks callbacks = new RecordingClassicCallbacks();
        ALLBlueClassicBridge.setAdapterProviderForTesting(() -> adapter);
        ALLBlueClassicBridge.setCallbacksForTesting(callbacks);

        // Secure connect fails after calling cancelDiscovery(); caller falls back to insecure RFCOMM.
        String secureErr =
                ALLBlueClassicBridge.connect(200L, "11:22:33:44:55:66", null, true, 1000L);
        assertNotNull(secureErr);
        assertTrue(secureErr, secureErr.startsWith("-9:"));
        assertEquals(
                List.of(
                        "getRemoteDevice:11:22:33:44:55:66",
                        "cancelDiscovery",
                        "createSecure:" + ALLBlueClassicBridge.SPP_STANDARD_UUID,
                        "socketConnect"),
                adapter.events);

        adapter.events.clear();
        assertNull(ALLBlueClassicBridge.connect(201L, "11:22:33:44:55:66", null, false, 1000L));
        assertEquals(
                List.of(
                        "getRemoteDevice:11:22:33:44:55:66",
                        "cancelDiscovery",
                        "createInsecure:" + ALLBlueClassicBridge.SPP_STANDARD_UUID,
                        "socketConnect"),
                adapter.events);

        // Verify bidirectional RFCOMM stream over fallback socket.
        byte[] tx = new byte[] {0x1B, 0x40, 0x41};
        assertEquals(tx.length, ALLBlueClassicBridge.write(201L, tx));
        assertArrayEquals(tx, adapter.lastSocket.written());

        byte[] rx = new byte[] {0x10, 0x04, 0x02};
        adapter.lastSocket.pushInbound(rx);
        assertTrue(callbacks.dataLatch.await(2, TimeUnit.SECONDS));
        assertArrayEquals(rx, callbacks.received());

        ALLBlueClassicBridge.closeConnection(201L);
        assertTrue(callbacks.disconnectedLatch.await(2, TimeUnit.SECONDS));
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void android14UsbPendingIntentIsExplicitMutableAndRetainsDupFdLifecycle()
            throws Exception {
        Application app = ApplicationProvider.getApplicationContext();
        String action = "io.allblue.android.USB_PERMISSION.test-vhil";
        Intent permissionIntent = ALLBlueUsbBridge.permissionIntent(action);
        assertEquals(action, permissionIntent.getAction());
        assertEquals(app.getPackageName(), permissionIntent.getPackage());

        int flags = ALLBlueUsbBridge.pendingIntentFlags();
        assertTrue((flags & PendingIntent.FLAG_MUTABLE) != 0);
        assertTrue((flags & PendingIntent.FLAG_UPDATE_CURRENT) != 0);

        // Android 14+ rejects mutable PendingIntent with implicit intents; explicit package succeeds.
        PendingIntent pending = PendingIntent.getBroadcast(app, 0, permissionIntent, flags);
        ShadowPendingIntent shadowPending = shadowOf(pending);
        assertEquals(app.getPackageName(), shadowPending.getSavedIntent().getPackage());
        assertTrue((shadowPending.getFlags() & PendingIntent.FLAG_MUTABLE) != 0);
        pending.cancel();

        // Real Robolectric broadcast delivery through awaitPermission() for grant & deny.
        int granted =
                ALLBlueUsbBridge.awaitPermission(
                        action,
                        1000L,
                        () -> {
                            Intent reply = new Intent(action);
                            reply.setPackage(app.getPackageName());
                            reply.putExtra(UsbManager.EXTRA_PERMISSION_GRANTED, true);
                            app.sendBroadcast(reply);
                            shadowOf(Looper.getMainLooper()).idle();
                        });
        assertEquals(0, granted);

        int denied =
                ALLBlueUsbBridge.awaitPermission(
                        action,
                        1000L,
                        () -> {
                            Intent reply = new Intent(action);
                            reply.setPackage(app.getPackageName());
                            reply.putExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false);
                            app.sendBroadcast(reply);
                            shadowOf(Looper.getMainLooper()).idle();
                        });
        assertEquals(ALLBlueUsbBridge.PERMISSION, denied);

        // Real OS file FD + dup() lifecycle modeling Android UsbDeviceConnection FD handoff to Rust.
        File backing = File.createTempFile("allblue-usb-fd-", ".bin");
        backing.deleteOnExit();
        try (FileOutputStream seed = new FileOutputStream(backing)) {
            seed.write(new byte[] {0x42, 0x7F});
        }
        ParcelFileDescriptor borrowed =
                ParcelFileDescriptor.open(backing, ParcelFileDescriptor.MODE_READ_ONLY);
        AtomicInteger closeCount = new AtomicInteger();
        int borrowedFd = borrowed.getFd();
        assertTrue(borrowedFd >= 0);
        int retainedFd =
                ALLBlueUsbBridge.retain(
                        borrowedFd,
                        () -> {
                            closeCount.incrementAndGet();
                            try {
                                borrowed.close();
                            } catch (IOException ignored) {
                                // Ignore test teardown close error.
                            }
                        });
        assertEquals(borrowedFd, retainedFd);

        // Duplicate retain on the same FD must reject and invoke the duplicate closer immediately.
        AtomicInteger duplicateCloser = new AtomicInteger();
        assertEquals(ALLBlueUsbBridge.IO, ALLBlueUsbBridge.retain(borrowedFd, duplicateCloser::incrementAndGet));
        assertEquals(1, duplicateCloser.get());

        // Native layer duplicates the borrowed FD while ALLBlueUsbBridge holds it open;
        // closing the Android connection keeps the independent OS FD valid.
        File procFd = new File("/proc/self/fd/" + borrowedFd);
        ParcelFileDescriptor nativeDup =
                ParcelFileDescriptor.open(
                        procFd.exists() ? procFd : backing, ParcelFileDescriptor.MODE_READ_ONLY);
        assertTrue(nativeDup.getFd() != borrowedFd);
        ALLBlueUsbBridge.closeConnection(retainedFd);
        ALLBlueUsbBridge.closeConnection(retainedFd);
        assertEquals(1, closeCount.get());

        try (ParcelFileDescriptor.AutoCloseInputStream in =
                new ParcelFileDescriptor.AutoCloseInputStream(nativeDup)) {
            assertEquals(0x42, in.read());
            assertEquals(0x7F, in.read());
            assertEquals(-1, in.read());
        }
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.R)
    public void api30UsbPendingIntentOmitsFlagMutable() {
        int flags = ALLBlueUsbBridge.pendingIntentFlags();
        assertTrue((flags & PendingIntent.FLAG_UPDATE_CURRENT) != 0);
        assertFalse((flags & PendingIntent.FLAG_MUTABLE) != 0);
    }

    @Test
    @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void realNativeLibAllblueLoopbackWorksInsideRobolectricUnderCheckJni() throws Exception {
        // Real native devices() call through ALLBlueAndroid (USB requires no runtime permission).
        assertTrue(ALLBlueAndroid.devices(Transport.USB, d -> false).isEmpty());

        // Real native liballblue.so loopback channel exercising direct ByteBuffer, Broadcast-Tee,
        // IVT_FF03, and CUSTOM_FLOW (1000) under -Xcheck:jni.
        BlockingQueue<byte[]> watched = new LinkedBlockingQueue<>();
        try (ALLBlueChannel ch = TestAndroidLoopback.open();
                WatchSubscription sub = ch.watch(watched::add)) {
            assertEquals(ConnectionState.CONNECTED, ch.state());
            assertEquals(64, ch.maxPacketSize());

            // Direct ByteBuffer zero-copy round-trip
            ByteBuffer directTx = ByteBuffer.allocateDirect(4);
            directTx.put(new byte[] {0x01, 0x02, 0x03, 0x04}).flip();
            ch.write(directTx);
            assertEquals(4, directTx.position());
            assertArrayEquals(new byte[] {0x01, 0x02, 0x03, 0x04}, ch.readExact(4, Duration.ofSeconds(2)));

            // Broadcast-Tee: clearReadBuffer() preserves Track A watch() stream
            ch.write(new byte[] {0x09});
            ch.clearReadBuffer();
            assertEquals(0, ch.tryRead(4).length);

            // CUSTOM_FLOW (1000) over real native liballblue.so
            assertEquals(1000, WriteMode.CUSTOM_FLOW.code());
            ch.setCustomFlow(new CustomFlowConfig(1, 8, pkt -> new FlowDecision(pkt[0] & 0xFF, 8)));
            TestAndroidLoopback.pushFlow(ch, new byte[] {2});
            byte[] flowPayload = new byte[] {10, 20, 30, 40, 50, 60, 70, 80, 90, 100};
            ch.write(flowPayload, WriteMode.CUSTOM_FLOW);
            assertArrayEquals(flowPayload, ch.readExact(flowPayload.length, Duration.ofSeconds(2)));

            // Watch Track A received directTx + cleared 0x09 + flow chunks.
            assertArrayEquals(new byte[] {0x01, 0x02, 0x03, 0x04}, watched.poll(2, TimeUnit.SECONDS));
            assertArrayEquals(new byte[] {0x09}, watched.poll(2, TimeUnit.SECONDS));
            assertArrayEquals(
                    new byte[] {10, 20, 30, 40, 50, 60, 70, 80}, watched.poll(2, TimeUnit.SECONDS));
            assertArrayEquals(new byte[] {90, 100}, watched.poll(2, TimeUnit.SECONDS));
        }
    }

    private static final class FakeClassicAdapter implements AdapterHandle {
        boolean failSecureConnect;
        final List<String> events = new CopyOnWriteArrayList<>();
        volatile FakeClassicSocket lastSocket;

        @Override
        public boolean isEnabled() {
            return true;
        }

        @Override
        public List<DeviceRecord> getBondedDevices() {
            return new ArrayList<>();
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
                public SocketHandle createRfcommSocketToServiceRecord(UUID uuid) throws IOException {
                    events.add("createSecure:" + uuid);
                    lastSocket = new FakeClassicSocket(events, failSecureConnect);
                    return lastSocket;
                }

                @Override
                public SocketHandle createInsecureRfcommSocketToServiceRecord(UUID uuid)
                        throws IOException {
                    events.add("createInsecure:" + uuid);
                    lastSocket = new FakeClassicSocket(events, false);
                    return lastSocket;
                }
            };
        }
    }

    private static final class FakeClassicSocket implements SocketHandle {
        private final List<String> events;
        private final boolean failConnect;
        private final PipedInputStream rxIn = new PipedInputStream(4096);
        private final PipedOutputStream rxFeed;
        private final ByteArrayOutputStream txOut = new ByteArrayOutputStream();
        private final AtomicBoolean closed = new AtomicBoolean(false);

        FakeClassicSocket(List<String> events, boolean failConnect) throws IOException {
            this.events = events;
            this.failConnect = failConnect;
            this.rxFeed = new PipedOutputStream(rxIn);
        }

        void pushInbound(byte[] data) throws IOException {
            rxFeed.write(data);
            rxFeed.flush();
        }

        byte[] written() {
            return txOut.toByteArray();
        }

        @Override
        public void connect() throws IOException {
            events.add("socketConnect");
            if (failConnect) {
                throw new IOException("Secure RFCOMM pairing rejected");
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
                try {
                    rxFeed.close();
                } catch (IOException ignored) {
                    // Ignore pipe close error.
                }
                rxIn.close();
            }
        }
    }

    private static final class RecordingClassicCallbacks
            implements ALLBlueClassicBridge.NativeCallbacks {
        final CountDownLatch dataLatch = new CountDownLatch(1);
        final CountDownLatch disconnectedLatch = new CountDownLatch(1);
        private final ByteArrayOutputStream rx = new ByteArrayOutputStream();

        byte[] received() {
            synchronized (rx) {
                return rx.toByteArray();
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
        public void onClassicDiscoveryFinished(long scanHandle) {}

        @Override
        public void onClassicData(long connHandle, byte[] data, int length) {
            synchronized (rx) {
                rx.write(data, 0, length);
            }
            dataLatch.countDown();
        }

        @Override
        public void onClassicDisconnected(long connHandle, int errorCode, String message) {
            disconnectedLatch.countDown();
        }
    }
}
