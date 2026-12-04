package io.allblue.android;

import static org.junit.Assert.assertArrayEquals;
import static org.robolectric.Shadows.shadowOf;

import android.Manifest;
import android.app.Application;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.wifi.WifiInfo;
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
    public void lossBelongsOnlyToTheSelectedNetworkAndCannotBeReversed() {
        Network hotspot = org.robolectric.shadows.ShadowNetwork.newInstance(41);
        Network other = org.robolectric.shadows.ShadowNetwork.newInstance(42);
        ALLBlueWifiHotspotBridge.JoinCallback first = new ALLBlueWifiHotspotBridge.JoinCallback();
        first.onAvailable(hotspot);
        first.onLost(other);
        org.junit.Assert.assertFalse(first.lost());
        first.onLost(hotspot);
        first.onAvailable(other);
        org.junit.Assert.assertTrue(first.lost());
        org.junit.Assert.assertEquals(hotspot, first.network());

        ALLBlueWifiHotspotBridge.JoinCallback replacement = new ALLBlueWifiHotspotBridge.JoinCallback();
        replacement.onAvailable(other);
        first.onLost(other);
        org.junit.Assert.assertFalse(replacement.lost());
        assertArrayEquals(new String[]{"-5"}, ALLBlueWifiHotspotBridge.sessionDetailed(-1));
    }

    @Test
    public void secondaryWifiCannotInheritThePrimarySsid() {
        Application app = RuntimeEnvironment.getApplication();
        ALLBlueAndroidHost.initialize(app);
        try {
            org.robolectric.shadows.ShadowConnectivityManager cm = shadowOf(ALLBlueNetBridge.connectivity());
            cm.clearAllNetworks();
            Network primary = org.robolectric.shadows.ShadowNetwork.newInstance(41);
            Network secondary = org.robolectric.shadows.ShadowNetwork.newInstance(42);
            WifiInfo info = ALLBlueNetBridge.radio().getConnectionInfo();
            shadowOf(info).setSSID("primary");
            for (Network network : new Network[]{primary, secondary}) {
                cm.addNetwork(network, null);
                NetworkCapabilities caps = org.robolectric.shadows.ShadowNetworkCapabilities.newInstance();
                shadowOf(caps).addTransportType(NetworkCapabilities.TRANSPORT_WIFI);
                cm.setNetworkCapabilities(network, caps);
            }
            org.junit.Assert.assertEquals("", ALLBlueWifiHotspotBridge.ssid(secondary));
            cm.removeNetwork(secondary);
            org.junit.Assert.assertEquals("primary", ALLBlueWifiHotspotBridge.ssid(primary));
            org.junit.Assert.assertEquals("", ALLBlueWifiHotspotBridge.ssid(secondary));
        } finally {
            ALLBlueAndroidHost.resetForTesting();
        }
    }

    @Test
    @Config(sdk = 33)
    public void callbackReadsRadioOnlyFromItsSelectedNetwork() {
        Network hotspot = org.robolectric.shadows.ShadowNetwork.newInstance(41);
        Network other = org.robolectric.shadows.ShadowNetwork.newInstance(42);
        WifiInfo selected = org.robolectric.shadows.ShadowWifiInfo.newInstance();
        NetworkCapabilities caps = org.robolectric.shadows.ShadowNetworkCapabilities.newInstance();
        shadowOf(caps).setTransportInfo(selected);
        ALLBlueWifiHotspotBridge.JoinCallback callback = new ALLBlueWifiHotspotBridge.JoinCallback(
                android.net.ConnectivityManager.NetworkCallback.FLAG_INCLUDE_LOCATION_INFO);
        callback.onAvailable(hotspot);
        callback.onCapabilitiesChanged(other, caps);
        org.junit.Assert.assertNull(callback.radio());
        callback.onCapabilitiesChanged(hotspot, caps);
        org.junit.Assert.assertSame(selected, callback.radio());
        callback.onCapabilitiesChanged(hotspot, org.robolectric.shadows.ShadowNetworkCapabilities.newInstance());
        org.junit.Assert.assertNull(callback.radio());
    }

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
