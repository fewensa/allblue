package io.allblue.android;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;
import static org.robolectric.util.ReflectionHelpers.ClassParameter.from;

import android.app.Application;
import android.content.Context;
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
@Config(sdk = 28)
public class UsbAttachmentTest {
    private static UsbDevice device(String path) {
        UsbDevice device = ReflectionHelpers.callConstructor(UsbDevice.class,
                from(String.class, path), from(int.class, 1), from(int.class, 2),
                from(int.class, 0), from(int.class, 0), from(int.class, 0),
                from(String.class, "Maker"), from(String.class, "Printer"),
                from(String.class, "1.0"), from(String.class, "duplicate"));
        ReflectionHelpers.callInstanceMethod(device, "setConfigurations",
                from(Parcelable[].class, new Parcelable[0]));
        return device;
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
        assertEquals(11, devices.length);
        int a = devices[4].equals(first.getDeviceName()) ? 1 : 6;
        int b = a == 1 ? 6 : 1;
        String id = devices[a], other = devices[b];
        assertNotEquals(id, other);
        assertEquals("", devices[a + 4]);
        assertEquals(-3, ALLBlueUsbBridge.access(id, false, 0));
        assertEquals(-3, ALLBlueUsbBridge.openSelected(id));

        host.addOrUpdateUsbDevice(first, true);
        assertEquals(0, ALLBlueUsbBridge.access(id, false, 0));
        assertEquals(-3, ALLBlueUsbBridge.access(other, false, 0));
        devices = ALLBlueUsbBridge.snapshot();
        assertEquals("duplicate", devices[(devices[1].equals(id) ? 1 : 6) + 4]);

        host.removeUsbDevice(first);
        assertEquals(-2, ALLBlueUsbBridge.openSelected(id));
        host.addOrUpdateUsbDevice(first, true);
        assertEquals(-2, ALLBlueUsbBridge.access(id, false, 0));
        assertEquals(-2, ALLBlueUsbBridge.openSelected(id));
        assertEquals(-3, ALLBlueUsbBridge.access(other, false, 0));
    }
}
