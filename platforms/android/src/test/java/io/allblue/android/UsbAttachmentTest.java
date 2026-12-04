package io.allblue.android;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;
import static org.robolectric.util.ReflectionHelpers.ClassParameter.from;

import android.app.Application;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.hardware.usb.UsbConfiguration;
import android.hardware.usb.UsbEndpoint;
import android.hardware.usb.UsbInterface;
import android.os.Looper;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import org.robolectric.annotation.Implementation;
import org.robolectric.annotation.Implements;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbManager;
import android.os.Parcelable;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowUsbManager;
import org.robolectric.util.ReflectionHelpers;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 28, shadows = UsbAttachmentTest.PermissionManager.class)
public class UsbAttachmentTest {
    @Implements(UsbManager.class)
    public static class PermissionManager extends ShadowUsbManager {
        final BlockingQueue<PendingIntent> requests = new LinkedBlockingQueue<>();
        @Implementation protected void requestPermission(UsbDevice device, PendingIntent reply) {
            requests.add(reply);
        }
    }

    private static UsbDevice device(String path) {
        UsbDevice device = ReflectionHelpers.callConstructor(UsbDevice.class,
                from(String.class, path), from(int.class, 1), from(int.class, 2),
                from(int.class, 0), from(int.class, 0), from(int.class, 0),
                from(String.class, "Maker"), from(String.class, "Printer"),
                from(String.class, "1.0"), from(String.class, "duplicate"));
        UsbConfiguration config = ReflectionHelpers.callConstructor(UsbConfiguration.class,
                from(int.class, 1), from(String.class, "Default"), from(int.class, 128), from(int.class, 50));
        UsbInterface iface = ReflectionHelpers.callConstructor(UsbInterface.class,
                from(int.class, 2), from(int.class, 1), from(String.class, "Printer"),
                from(int.class, 7), from(int.class, 1), from(int.class, 2));
        UsbEndpoint ep = ReflectionHelpers.callConstructor(UsbEndpoint.class, from(int.class, 1),
                from(int.class, 2), from(int.class, 64), from(int.class, 0));
        ReflectionHelpers.callInstanceMethod(iface, "setEndpoints",
                from(Parcelable[].class, new Parcelable[] {ep}));
        ReflectionHelpers.callInstanceMethod(config, "setInterfaces",
                from(Parcelable[].class, new Parcelable[] {iface}));
        ReflectionHelpers.callInstanceMethod(device, "setConfigurations",
                from(Parcelable[].class, new Parcelable[] {config}));
        return device;
    }

    @org.junit.After public void releaseHost() {
        ALLBlueUsbBridge.releaseTracker();
        ALLBlueAndroidHost.resetForTesting();
    }

    @Test public void grantAndStaleOpenAreScopedToOneAttachment() {
        Application app = RuntimeEnvironment.getApplication();
        ALLBlueAndroidHost.initialize(app);
        ShadowUsbManager host = shadowOf((UsbManager) app.getSystemService(Context.USB_SERVICE));
        UsbDevice first = device("/dev/bus/usb/001/001");
        UsbDevice peer = device("/dev/bus/usb/001/002");
        host.addOrUpdateUsbDevice(first, false);
        host.addOrUpdateUsbDevice(peer, false);
        String[] devices = ALLBlueUsbBridge.snapshot();
        assertEquals(15, devices.length);
        int a = devices[4].equals(first.getDeviceName()) ? 1 : 8;
        int b = a == 1 ? 8 : 1;
        String id = devices[a], other = devices[b];
        assertNotEquals(id, other);
        assertEquals(first.getDeviceName(), devices[a + 5]);
        assertEquals("2,1,7,1,2,1", devices[a + 6]);
        assertEquals("", devices[a + 4]);
        assertEquals(-3, ALLBlueUsbBridge.access(id, false, 0));
        assertEquals(-3, ALLBlueUsbBridge.openSelected(id));

        host.addOrUpdateUsbDevice(first, true);
        assertEquals(0, ALLBlueUsbBridge.access(id, false, 0));
        assertEquals(-3, ALLBlueUsbBridge.access(other, false, 0));
        devices = ALLBlueUsbBridge.snapshot();
        assertEquals("duplicate", devices[(devices[1].equals(id) ? 1 : 8) + 4]);

        host.removeUsbDevice(first);
        assertEquals(-2, ALLBlueUsbBridge.openSelected(id));
        host.addOrUpdateUsbDevice(first, true);
        assertEquals(-2, ALLBlueUsbBridge.access(id, false, 0));
        assertEquals(-2, ALLBlueUsbBridge.openSelected(id));
        assertEquals(-3, ALLBlueUsbBridge.access(other, false, 0));
    }

    @Test public void cancelledGrantWakesAndCannotAnswerRetry() throws Exception {
        Application app = RuntimeEnvironment.getApplication();
        ALLBlueAndroidHost.initialize(app);
        PermissionManager host = (PermissionManager) shadowOf((UsbManager) app.getSystemService(Context.USB_SERVICE));
        UsbDevice first = device("/dev/bus/usb/001/001");
        host.addOrUpdateUsbDevice(first, false);
        String id = ALLBlueUsbBridge.snapshot()[1];
        ExecutorService worker = Executors.newSingleThreadExecutor();
        AtomicInteger control = new AtomicInteger(0);
        try {
            Future<Integer> waiting = worker.submit(() -> ALLBlueUsbBridge.access(id, true, 30000, control::get));
            PendingIntent stale = host.requests.poll(3, TimeUnit.SECONDS);
            assertNotNull(stale);
            control.set(-11);
            assertEquals(Integer.valueOf(-11), waiting.get(2, TimeUnit.SECONDS));
            assertEquals(-3, ALLBlueUsbBridge.openSelected(id));

            control.set(-4);
            assertEquals(Integer.valueOf(-4), worker.submit(() ->
                    ALLBlueUsbBridge.access(id, true, 30000, control::get)).get(2, TimeUnit.SECONDS));
            assertTrue(host.requests.isEmpty());

            control.set(0);
            Future<Integer> retry = worker.submit(() -> ALLBlueUsbBridge.access(id, true, 30000, control::get));
            PendingIntent fresh = host.requests.poll(3, TimeUnit.SECONDS);
            assertNotNull(fresh);
            assertThrows(PendingIntent.CanceledException.class, () -> stale.send());
            host.addOrUpdateUsbDevice(first, true);
            fresh.send(app, 0, new Intent().putExtra(UsbManager.EXTRA_DEVICE, first)
                    .putExtra(UsbManager.EXTRA_PERMISSION_GRANTED, true));
            shadowOf(Looper.getMainLooper()).idle();
            assertEquals(Integer.valueOf(0), retry.get(2, TimeUnit.SECONDS));
        } finally {
            worker.shutdownNow();
        }
    }

    @Test public void concurrentRequestsUseTheirOwnReplyAndRejectDetachedAttachments() throws Exception {
        Application app = RuntimeEnvironment.getApplication();
        ALLBlueAndroidHost.initialize(app);
        PermissionManager host = (PermissionManager) shadowOf((UsbManager) app.getSystemService(Context.USB_SERVICE));
        UsbDevice first = device("/dev/bus/usb/001/001"), peer = device("/dev/bus/usb/001/002");
        host.addOrUpdateUsbDevice(first, false);
        host.addOrUpdateUsbDevice(peer, false);
        String[] devices = ALLBlueUsbBridge.snapshot();
        int a = devices[6].equals(first.getDeviceName()) ? 1 : 8;
        String id = devices[a], other = devices[a == 1 ? 8 : 1];
        ExecutorService workers = Executors.newFixedThreadPool(2);
        try {
            Future<Integer> waiting = workers.submit(() -> ALLBlueUsbBridge.access(id, true, 5000));
            PendingIntent replyA = host.requests.poll(3, TimeUnit.SECONDS);
            assertNotNull(replyA);
            Future<Integer> second = workers.submit(() -> ALLBlueUsbBridge.access(other, true, 5000));
            PendingIntent replyB = host.requests.poll(3, TimeUnit.SECONDS);
            assertNotNull(replyB);
            host.addOrUpdateUsbDevice(peer, true);
            replyB.send(app, 0, new Intent().putExtra(UsbManager.EXTRA_DEVICE, peer)
                    .putExtra(UsbManager.EXTRA_PERMISSION_GRANTED, true));
            replyA.send(app, 0, new Intent().putExtra(UsbManager.EXTRA_DEVICE, first)
                    .putExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false));
            shadowOf(Looper.getMainLooper()).idle();
            assertEquals(Integer.valueOf(0), second.get(3, TimeUnit.SECONDS));
            assertEquals(Integer.valueOf(-3), waiting.get(3, TimeUnit.SECONDS));

            waiting = workers.submit(() -> ALLBlueUsbBridge.access(id, true, 5000));
            PendingIntent stale = host.requests.poll(3, TimeUnit.SECONDS);
            assertNotNull(stale);
            host.removeUsbDevice(first);
            app.sendBroadcast(new Intent(UsbManager.ACTION_USB_DEVICE_DETACHED)
                    .putExtra(UsbManager.EXTRA_DEVICE, first));
            shadowOf(Looper.getMainLooper()).idle();
            assertEquals(Integer.valueOf(-2), waiting.get(3, TimeUnit.SECONDS));
            assertThrows(PendingIntent.CanceledException.class, () -> stale.send());
            host.addOrUpdateUsbDevice(first, false);
            assertEquals(-2, ALLBlueUsbBridge.openSelected(id));
            assertEquals(0, ALLBlueUsbBridge.access(other, false, 0));
            devices = ALLBlueUsbBridge.snapshot();
            String replacement = devices[devices[6].equals(first.getDeviceName()) ? 1 : 8];
            assertEquals(Integer.valueOf(-4), workers.submit(() ->
                    ALLBlueUsbBridge.access(replacement, true, 10)).get(3, TimeUnit.SECONDS));
        } finally {
            workers.shutdownNow();
        }
    }
}
