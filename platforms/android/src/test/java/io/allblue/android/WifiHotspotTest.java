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
    // Robolectric implements the API 23 instance methods; provide the API 21–22 static pair.
    @org.robolectric.annotation.Implements(android.net.ConnectivityManager.class)
    public static class LegacyConnectivity extends org.robolectric.shadows.ShadowConnectivityManager {
        private static Network selected;
        @org.robolectric.annotation.Implementation
        protected static Network getProcessDefaultNetwork() { return selected; }
        @org.robolectric.annotation.Implementation
        protected static boolean setProcessDefaultNetwork(Network network) { selected = network; return true; }
    }

    @Test
    @Config(sdk = {21, 22}, shadows = LegacyConnectivity.class)
    public void borrowedNetworkStaysPinnedUntilReleased() throws Exception {
        Application app = RuntimeEnvironment.getApplication();
        ALLBlueAndroidHost.initialize(app);
        try {
            org.robolectric.shadows.ShadowConnectivityManager cm = shadowOf(ALLBlueNetBridge.connectivity());
            cm.clearAllNetworks();
            Network first = org.robolectric.shadows.ShadowNetwork.newInstance(41);
            Network next = org.robolectric.shadows.ShadowNetwork.newInstance(42);
            NetworkCapabilities caps = org.robolectric.shadows.ShadowNetworkCapabilities.newInstance();
            shadowOf(caps).addTransportType(NetworkCapabilities.TRANSPORT_WIFI);
            android.net.LinkProperties props = new android.net.LinkProperties();
            org.robolectric.util.ReflectionHelpers.callInstanceMethod(props, "setInterfaceName",
                    org.robolectric.util.ReflectionHelpers.ClassParameter.from(String.class, "lo"));
            org.robolectric.util.ReflectionHelpers.callInstanceMethod(props, "addLinkAddress",
                    org.robolectric.util.ReflectionHelpers.ClassParameter.from(android.net.LinkAddress.class,
                            org.robolectric.util.ReflectionHelpers.callConstructor(android.net.LinkAddress.class,
                                    org.robolectric.util.ReflectionHelpers.ClassParameter.from(java.net.InetAddress.class, java.net.InetAddress.getByName("127.0.0.1")),
                                    org.robolectric.util.ReflectionHelpers.ClassParameter.from(int.class, 8))));
            cm.addNetwork(first, null);
            cm.setNetworkCapabilities(first, caps);
            cm.setLinkProperties(first, props);
            shadowOf(ALLBlueNetBridge.radio().getConnectionInfo()).setSSID("Printer");
            String[] borrowed = ALLBlueWifiHotspotBridge.borrowDetailed("Printer", false);
            org.junit.Assert.assertEquals(12, borrowed.length);
            org.junit.Assert.assertEquals("", borrowed[7]);
            int id = Integer.parseInt(borrowed[11]);
            org.junit.Assert.assertEquals("Printer", ALLBlueWifiHotspotBridge.sessionDetailed(id)[1]);
            org.junit.Assert.assertEquals(first, ALLBlueWifiHotspotBridge.borrowedNetwork(id));
            int route = ProcessNetworkBinding.acquireBorrowed(id);
            org.junit.Assert.assertTrue(route > 0);
            org.junit.Assert.assertEquals(first, android.net.ConnectivityManager.getProcessDefaultNetwork());
            org.junit.Assert.assertEquals(0, ProcessNetworkBinding.releaseHandle(route));
            org.junit.Assert.assertNull(android.net.ConnectivityManager.getProcessDefaultNetwork());
            cm.removeNetwork(first);
            cm.setNetworkCapabilities(first, null);
            cm.addNetwork(next, null);
            cm.setNetworkCapabilities(next, caps);
            cm.setLinkProperties(next, props);
            assertArrayEquals(new String[]{"-5"}, ALLBlueWifiHotspotBridge.sessionDetailed(id));
            org.junit.Assert.assertEquals(-5, ProcessNetworkBinding.acquireBorrowed(id));
            org.junit.Assert.assertEquals(0, ALLBlueWifiHotspotBridge.close(id));
            org.junit.Assert.assertEquals(-5, ProcessNetworkBinding.acquireBorrowed(id));
            org.junit.Assert.assertEquals("Printer", ALLBlueWifiHotspotBridge.matchingDetailed("Printer", false)[1]);
        } finally {
            ALLBlueAndroidHost.resetForTesting();
        }
    }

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
            assertArrayEquals(new String[]{"-11"}, ALLBlueWifiHotspotBridge.connect(
                    "Front", true, "", 0, 10000, true, () -> cm.getNetworkCallbacks().size() > initial));
            org.junit.Assert.assertEquals(initial, cm.getNetworkCallbacks().size());
            assertArrayEquals(new String[]{"-4"}, ALLBlueWifiHotspotBridge.connect(
                    "Front", true, "", 0, 0, true, null));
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
