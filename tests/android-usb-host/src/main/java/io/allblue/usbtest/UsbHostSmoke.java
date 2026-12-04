package io.allblue.usbtest;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Context;
import android.hardware.usb.UsbManager;
import android.os.Bundle;
import io.allblue.android.ALLBlueAndroidHost;
import io.allblue.core.ALLBlueDevice;
import io.allblue.core.ALLBlueException;
import io.allblue.core.Transport;
import io.allblue.core.UsbDetail;
import io.allblue.core.endpoint.UsbEndpoint;
import io.allblue.java.ALLBlue;
import io.allblue.java.UsbHotplugWatcher;
import java.time.Duration;
import java.util.List;

/** Runs without an OTG fixture, without requesting permission or writing to attached hardware. */
public final class UsbHostSmoke extends Instrumentation {
    @Override public void onCreate(Bundle args) { super.onCreate(args); start(); }

    @Override public void onStart() {
        Bundle results = new Bundle();
        try {
            Context context = getTargetContext();
            ALLBlueAndroidHost.initialize(context);
            UsbManager host = (UsbManager) context.getSystemService(Context.USB_SERVICE);
            if (host == null) throw new AssertionError("UsbManager unavailable");
            List<ALLBlueDevice> devices = ALLBlue.devices(Transport.USB);
            if (devices.size() != host.getDeviceList().size()) throw new AssertionError("snapshot size");
            for (ALLBlueDevice device : devices) {
                UsbDetail detail = (UsbDetail) device.detail();
                if (!host.getDeviceList().containsKey(detail.deviceName())) throw new AssertionError("wrong host device");
                if (!((UsbEndpoint)device.toEndpoint()).deviceId().equals(device.id()))
                    throw new AssertionError("lost attachment ID");
            }
            try (UsbHotplugWatcher watcher = UsbHotplugWatcher.watch()) { watcher.next(Duration.ZERO); }
            try (var stale = ALLBlue.open(UsbEndpoint.builder(0x1209, 1).deviceId("absent-test-attachment").build())) {
                throw new AssertionError("Opened missing attachment");
            } catch (ALLBlueException.NotFound expected) {}
            results.putString("result", "PASS API " + android.os.Build.VERSION.SDK_INT +
                    ", enumerated " + devices.size() + ", watcher opened and closed, stale open returned NotFound");
            finish(Activity.RESULT_OK, results);
        } catch (Throwable failure) {
            results.putString("error", android.util.Log.getStackTraceString(failure));
            finish(Activity.RESULT_CANCELED, results);
        }
    }
}
