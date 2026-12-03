package io.allblue.android;

import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;
import android.Manifest;
import android.app.Application;
import android.os.Build;
import androidx.test.core.app.ApplicationProvider;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.annotation.Config;

@RunWith(AllBlueRobolectricRunner.class)
public class AndroidNetVhilTest {
    @Test @Config(sdk = 34)
    public void missingRadioGrantsReturnPermissionStatus() {
        Application app = ApplicationProvider.getApplicationContext();
        ALLBlueAndroid.init(app);
        shadowOf(app).denyPermissions(Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.NEARBY_WIFI_DEVICES);
        assertArrayEquals(new String[]{"-3"}, ALLBlueWifiHotspotBridge.scan(50));
        assertArrayEquals(new String[]{"-3"},
            ALLBlueWifiHotspotBridge.connect("local", false, "", 0, 50));
    }
    @Test @Config(sdk = 34)
    public void detailedScanCopiesRadioMeasurements() {
        Application app = ApplicationProvider.getApplicationContext();
        ALLBlueAndroid.init(app);
        shadowOf(app).grantPermissions(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.NEARBY_WIFI_DEVICES);
        android.net.wifi.ScanResult ap = new android.net.wifi.ScanResult();
        ap.SSID = "local";
        ap.capabilities = "[PSK]";
        ap.BSSID = "00:11:22:33:44:55";
        ap.level = -61;
        ap.frequency = 2412;
        ap.timestamp = 12345000;
        shadowOf(ALLBlueNetBridge.radio()).setScanResults(java.util.Collections.singletonList(ap));
        assertArrayEquals(new String[]{"0", "local", "1", ap.BSSID, "-61", "2412", "12345"},
                ALLBlueWifiHotspotBridge.scanDetailed(50));
    }

    @Test @Config(sdk = 34)
    public void cancelledAssociationSignalReturnsCancelled() {
        ALLBlueAndroid.init(ApplicationProvider.getApplicationContext());
        android.os.CancellationSignal signal = new android.os.CancellationSignal();
        signal.cancel();
        io.allblue.core.WifiHotspotConfig config = new io.allblue.core.WifiHotspotConfig("local",
                io.allblue.core.SsidMatch.EXACT, null, io.allblue.core.WifiSecurity.OPEN,
                true, java.time.Duration.ofSeconds(1));
        assertEquals(io.allblue.core.ErrorCode.CANCELLED, assertThrows(io.allblue.core.ALLBlueException.Cancelled.class,
                () -> ALLBlueAndroid.connectHotspot(config, signal)).code());
    }

    @Test @Config(sdk = 28)
    public void associationIsGatedByPlatformVersion() {
        assertArrayEquals(new String[]{"-7"},
            ALLBlueWifiHotspotBridge.connect("local", true, "", 0, 50));
    }
    @Test @Config(sdk = Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    public void absentNetworkProducesAnEmptySnapshot() throws Exception {
        assertArrayEquals(new String[]{"0"}, ALLBlueNetBridge.link(null, ""));
    }
}
