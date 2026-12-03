package io.allblue.android;

import static org.junit.Assert.assertArrayEquals;
import static org.robolectric.Shadows.shadowOf;

import android.Manifest;
import android.app.Application;
import android.net.wifi.ScanResult;
import java.util.Collections;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 30)
public class WifiHotspotTest {
    @Test
    public void cancellationUnregistersPendingRequest() {
        Application app = RuntimeEnvironment.getApplication();
        shadowOf(app).grantPermissions(Manifest.permission.ACCESS_FINE_LOCATION);
        ALLBlueAndroidHost.initialize(app);
        try {
            org.robolectric.shadows.ShadowConnectivityManager cm = shadowOf(ALLBlueNetBridge.connectivity());
            int initial = cm.getNetworkCallbacks().size();
            String[] status = ALLBlueWifiHotspotBridge.connect("Front Desk", false, "", 0, 10000, true,
                    () -> cm.getNetworkCallbacks().size() > initial);
            assertArrayEquals(new String[]{"-11"}, status);
            org.junit.Assert.assertEquals(initial, cm.getNetworkCallbacks().size());
        } finally {
            ALLBlueAndroidHost.resetForTesting();
        }
    }

    @Test
    public void unsupportedSecurityRemainsVisible() {
        for (String flags : new String[]{"[WEP]", "[RSN-EAP]", "[OWE]", "[WAPI-PSK]", "[UNKNOWN]"}) {
            org.junit.Assert.assertEquals("3", ALLBlueWifiHotspotBridge.security(flags));
        }
        org.junit.Assert.assertEquals("0", ALLBlueWifiHotspotBridge.security("[OPEN][ESS]"));
    }

    @Test
    public void scanIncludesRadioMeasurements() {
        Application app = RuntimeEnvironment.getApplication();
        shadowOf(app).grantPermissions(Manifest.permission.ACCESS_FINE_LOCATION);
        ALLBlueAndroidHost.initialize(app);
        try {
            ScanResult point = new ScanResult();
            point.SSID = "Front Desk";
            point.BSSID = "00:11:22:33:44:55";
            point.capabilities = "[WPA2-PSK]";
            point.level = -63;
            point.frequency = 2412;
            point.timestamp = 1234567;
            shadowOf(ALLBlueNetBridge.radio()).setScanResults(Collections.singletonList(point));
            assertArrayEquals(new String[]{"0", "Front Desk", "1", point.BSSID, "-63", "2412", "1234"},
                    ALLBlueWifiHotspotBridge.scanDetailed(100));
        } finally {
            ALLBlueAndroidHost.resetForTesting();
        }
    }
}
