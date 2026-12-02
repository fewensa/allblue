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
