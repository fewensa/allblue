package io.allblue.android;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.robolectric.Shadows.shadowOf;

import android.app.Application;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.content.Intent;
import android.os.Looper;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.junit.After;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 33)
public class ClassicNameChangeTest {
    @After
    public void reset() {
        ALLBlueClassicBridge.resetForTesting();
        ALLBlueAndroidHost.resetForTesting();
    }

    @Test
    public void nameChangeUsesTheLastRssiForThatDevice() {
        Application app = RuntimeEnvironment.getApplication();
        shadowOf(app).grantPermissions(ALLBlueAndroidHost.PERMISSION_BLUETOOTH_SCAN,
                ALLBlueAndroidHost.PERMISSION_BLUETOOTH_CONNECT);
        ALLBlueAndroidHost.initialize(app);
        BluetoothAdapter adapter = BluetoothAdapter.getDefaultAdapter();
        shadowOf(adapter).setEnabled(true);
        BluetoothDevice device = adapter.getRemoteDevice("01:23:45:67:89:AB");
        List<String> seen = new ArrayList<>();
        ALLBlueClassicBridge.setCallbacksForTesting(new ALLBlueClassicBridge.NativeCallbacks() {
            public void onClassicDeviceFound(long handle, String address, String name,
                    boolean bonded, boolean hasRssi, int rssi, String[] uuids) {
                seen.add(name + "/" + hasRssi + "/" + rssi);
            }
            public void onClassicDiscoveryFinished(long handle) {}
            public void onClassicData(long handle, byte[] data, int length) {}
            public void onClassicDisconnected(long handle, int code, String message) {}
        });
        assertNull(ALLBlueClassicBridge.startDiscovery(1));
        app.sendBroadcast(new Intent(BluetoothDevice.ACTION_FOUND)
                .putExtra(BluetoothDevice.EXTRA_DEVICE, device)
                .putExtra(BluetoothDevice.EXTRA_NAME, "Old\0\0")
                .putExtra(BluetoothDevice.EXTRA_RSSI, (short) -61));
        app.sendBroadcast(new Intent(BluetoothDevice.ACTION_NAME_CHANGED)
                .putExtra(BluetoothDevice.EXTRA_DEVICE, device)
                .putExtra(BluetoothDevice.EXTRA_NAME, "New\0ignored"));
        shadowOf(Looper.getMainLooper()).idle();
        assertEquals(Arrays.asList("Old/true/-61", "New/true/-61"), seen);
    }
}
