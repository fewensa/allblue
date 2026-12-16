package io.allblue.android;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.net.*;
import android.net.wifi.*;
import android.os.*;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

/** Optional Wi-Fi radio operations. Runtime grants belong to the host application. */
public final class ALLBlueWifiHotspotBridge {
    private ALLBlueWifiHotspotBridge() {}
    private static final ConcurrentHashMap<Integer, Network> BORROWED = new ConcurrentHashMap<>();
    private static final AtomicInteger NEXT = new AtomicInteger();
    private static final ConcurrentHashMap<Integer, JoinCallback> SESSIONS =
        new ConcurrentHashMap<>();

    static boolean granted(String permission) {
        Context ctx = ALLBlueNetBridge.context();
        return ctx.checkPermission(permission, android.os.Process.myPid(), android.os.Process.myUid())
            == PackageManager.PERMISSION_GRANTED;
    }
    static boolean permitted(boolean scan) {
        if (Build.VERSION.SDK_INT < 23) return true;
        if (Build.VERSION.SDK_INT >= 33 && ALLBlueNetBridge.context().getApplicationInfo().targetSdkVersion >= 33) {
            if (!granted(Manifest.permission.NEARBY_WIFI_DEVICES)) return false;
            return !scan || granted(Manifest.permission.ACCESS_FINE_LOCATION);
        }
        return granted(Manifest.permission.ACCESS_FINE_LOCATION);
    }
    public static String[] scan(long timeoutMs) {
        return scan(false);
    }
    public static String[] scanDetailed(long timeoutMs) {
        return scan(true);
    }
    private static String[] scan(boolean detailed) {
        try {
            if (!permitted(true)) return new String[]{"-3"};
            WifiManager radio = ALLBlueNetBridge.radio();
            radio.startScan();
            List<String> rows = new ArrayList<>();
            rows.add("0");
            for (ScanResult ap : radio.getScanResults()) {
                if (ap.SSID == null || ap.SSID.isEmpty()) continue;
                rows.add(ap.SSID);
                rows.add(security(ap.capabilities));
                if (detailed) {
                    rows.add(bssid(ap.BSSID));
                    rows.add(Integer.toString(ap.level));
                    rows.add(ap.frequency > 0 ? Integer.toString(ap.frequency) : "");
                    rows.add(ap.timestamp > 0 ? Long.toString(ap.timestamp / 1000) : "");
                }
            }
            return rows.toArray(new String[0]);
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (RuntimeException e) { return new String[]{"-9"}; }
    }
    static String security(String flags) {
        if (flags == null || flags.contains("EAP") || flags.contains("WEP") ||
                flags.contains("OWE") || flags.contains("WAPI") || flags.contains("802.1X")) return "3";
        if (flags.contains("SAE")) return "2";
        if (flags.contains("PSK")) return "1";
        return flags.replace("[ESS]", "").replace("[WPS]", "").replace("[OPEN]", "").isEmpty()
            ? "0" : "3";
    }
    private static String bssid(String address) {
        return address == null || "02:00:00:00:00:00".equals(address) ? "" : address;
    }
    private static WifiInfo wifiInfo(Network n) {
        if (n == null) return null;
        ConnectivityManager cm = ALLBlueNetBridge.connectivity();
        if (Build.VERSION.SDK_INT >= 29) {
            NetworkCapabilities caps = cm.getNetworkCapabilities(n);
            if (caps != null && caps.getTransportInfo() instanceof WifiInfo)
                return (WifiInfo) caps.getTransportInfo();
            if (Build.VERSION.SDK_INT >= 31) return null;
        }
        // The legacy radio reports a global connection. Attribute it only when
        // there is exactly one Wi-Fi network and it is the requested Network.
        Network only = null;
        for (Network candidate : cm.getAllNetworks()) {
            NetworkCapabilities caps = cm.getNetworkCapabilities(candidate);
            if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
                if (only != null) return null;
                only = candidate;
            }
        }
        return n.equals(only) ? ALLBlueNetBridge.radio().getConnectionInfo() : null;
    }
    static String ssid(Network network) { return ssid(wifiInfo(network)); }
    private static String ssid(WifiInfo info) {
        String name = info == null ? null : info.getSSID();
        if (name == null || WifiManager.UNKNOWN_SSID.equals(name)) return "";
        return name.length() >= 2 && name.startsWith("\"") && name.endsWith("\"")
            ? name.substring(1, name.length() - 1) : name;
    }
    private static String[] link(Network n, WifiInfo info, boolean detailed) throws IOException {
        String[] result = ALLBlueNetBridge.link(n, ssid(info));
        if (!detailed || result.length == 1) return result;
        String[] extended = java.util.Arrays.copyOf(result, result.length + 3);
        extended[result.length] = info == null ? "" : bssid(info.getBSSID());
        extended[result.length + 1] = info == null || info.getRssi() == -127 ? "" : Integer.toString(info.getRssi());
        extended[result.length + 2] = info == null || info.getFrequency() <= 0 ? "" : Integer.toString(info.getFrequency());
        return extended;
    }
    public static String[] current() { return current(false); }
    public static String[] currentDetailed() { return current(true); }
    private static String[] current(boolean detailed) {
        try {
            Network n = ALLBlueNetBridge.wifiNetwork();
            return link(n, wifiInfo(n), detailed);
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (IOException | RuntimeException e) { return new String[]{"-9"}; }
    }
    /** Select a pre-existing association without requesting or releasing it. */
    public static String[] matchingDetailed(String ssid, boolean prefix) {
        return matching(ssid, prefix, false);
    }

    /** Hold only the identity of the observed network. The OS owns this association. */
    public static String[] borrowDetailed(String ssid, boolean prefix) {
        return matching(ssid, prefix, true);
    }

    private static String[] matching(String ssid, boolean prefix, boolean borrow) {
        try {
            ConnectivityManager cm = ALLBlueNetBridge.connectivity();
            for (Network n : cm.getAllNetworks()) {
                NetworkCapabilities caps = cm.getNetworkCapabilities(n);
                if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) continue;
                WifiInfo radio = wifiInfo(n);
                String actual = ssid(radio);
                if (!actual.isEmpty() && (prefix ? actual.startsWith(ssid) : actual.equals(ssid))) {
                    String[] result = link(n, radio, true);
                    if (result.length <= 1) continue;
                    if (!borrow) return result;
                    int id = NEXT.incrementAndGet();
                    String[] borrowed = java.util.Arrays.copyOf(result, result.length + 1);
                    borrowed[result.length] = Integer.toString(id);
                    BORROWED.put(id, n);
                    return borrowed;
                }
            }
            return new String[]{"0"};
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (IOException | RuntimeException e) { return new String[]{"-9"}; }
    }

    /** Observe a borrowed association by its Network handle. */
    public static String[] selectedDetailed(long handle) {
        if (Build.VERSION.SDK_INT < 23) return new String[]{"-7"};
        try {
            Network n = Network.fromNetworkHandle(handle);
            NetworkCapabilities caps = ALLBlueNetBridge.connectivity().getNetworkCapabilities(n);
            if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI))
                return new String[]{"-5"};
            return link(n, wifiInfo(n), true);
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (IOException | RuntimeException e) { return new String[]{"-9"}; }
    }

    /** One request, pinned to its first Network. Late callbacks cannot revive a lost lease. */
    static final class JoinCallback extends ConnectivityManager.NetworkCallback {
        final CountDownLatch ready = new CountDownLatch(1);
        private Network selected;
        private WifiInfo radio;
        private boolean lost;

        JoinCallback() {}
        JoinCallback(int flags) { super(flags); }
        @Override public synchronized void onAvailable(Network network) {
            if (selected == null && !lost) selected = network;
            ready.countDown();
        }
        @Override public synchronized void onCapabilitiesChanged(Network network, NetworkCapabilities caps) {
            if (network.equals(selected) && !lost)
                radio = caps.getTransportInfo() instanceof WifiInfo ? (WifiInfo) caps.getTransportInfo() : null;
        }
        @Override public synchronized void onLost(Network network) {
            if (network.equals(selected)) lost = true;
        }
        @Override public synchronized void onUnavailable() {
            if (selected == null) lost = true;
            ready.countDown();
        }
        synchronized Network network() { return selected; }
        synchronized boolean lost() { return lost; }
        synchronized WifiInfo radio() { return radio; }
    }

    static Network borrowedNetwork(int id) { return BORROWED.get(id); }

    /** Recheck this request's selected Network, even if the default network changes. */
    public static String[] sessionDetailed(int id) {
        Network borrowed = BORROWED.get(id);
        if (borrowed != null) {
            try {
                NetworkCapabilities caps = ALLBlueNetBridge.connectivity().getNetworkCapabilities(borrowed);
                if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI))
                    return new String[]{"-5"};
                return link(borrowed, wifiInfo(borrowed), true);
            } catch (SecurityException e) { return new String[]{"-3"}; }
            catch (IOException | RuntimeException e) { return new String[]{"-9"}; }
        }
        JoinCallback callback = SESSIONS.get(id);
        if (callback == null || callback.lost()) return new String[]{"-5"};
        try {
            Network network = callback.network();
            WifiInfo info = callback.radio();
            String[] result = link(network, info != null ? info : wifiInfo(network), true);
            return callback.lost() ? new String[]{"-5"} : result;
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (IOException | RuntimeException e) { return new String[]{"-9"}; }
    }

    public static String[] connect(String ssid, boolean prefix, String key, int security, long timeoutMs) {
        return connect(ssid, prefix, key, security, timeoutMs, false, null);
    }
    private static native boolean joinCancelled(long id);
    public static String[] connectDetailed(String ssid, boolean prefix, String key, int security, long timeoutMs, long cancelId) {
        return connect(ssid, prefix, key, security, timeoutMs, true, cancelId == 0 ? null : () -> joinCancelled(cancelId));
    }
    interface Cancellation { boolean cancelled(); }
    static String[] connect(String ssid, boolean prefix, String key, int security, long timeoutMs, boolean detailed, Cancellation cancellation) {
        if (security < 0 || security > 2 || Build.VERSION.SDK_INT < 29) return new String[]{"-7"};
        ConnectivityManager cm = ALLBlueNetBridge.connectivity();
        JoinCallback callback = Build.VERSION.SDK_INT >= 31
            ? new JoinCallback(ConnectivityManager.NetworkCallback.FLAG_INCLUDE_LOCATION_INFO) : new JoinCallback();
        boolean release = false;
        try {
            if (!permitted(false)) return new String[]{"-3"};
            WifiNetworkSpecifier.Builder spec = new WifiNetworkSpecifier.Builder();
            if (prefix) spec.setSsidPattern(new PatternMatcher(ssid, PatternMatcher.PATTERN_PREFIX));
            else spec.setSsid(ssid);
            if (security == 1) spec.setWpa2Passphrase(key);
            if (security == 2) spec.setWpa3Passphrase(key);
            NetworkRequest req = new NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .setNetworkSpecifier(spec.build()).build();
            if (cancellation != null && cancellation.cancelled()) return new String[]{"-11"};
            cm.requestNetwork(req, callback);
            release = true;
            long start = SystemClock.elapsedRealtime();
            long remaining = timeoutMs;
            while (!callback.ready.await(cancellation == null ? remaining : Math.min(remaining, 25), TimeUnit.MILLISECONDS)) {
                if (cancellation != null && cancellation.cancelled()) return new String[]{"-11"};
                remaining = timeoutMs - (SystemClock.elapsedRealtime() - start);
                if (remaining <= 0) return new String[]{"-4"};
            }
            Network network = callback.network();
            if (network == null) return new String[]{"-2"};
            String[] info;
            do {
                if (cancellation != null && cancellation.cancelled()) return new String[]{"-11"};
                if (callback.lost()) return new String[]{"-5"};
                WifiInfo radio = callback.radio();
                if (radio == null) radio = wifiInfo(network);
                String actual = ssid(radio);
                if (!actual.isEmpty() && !(prefix ? actual.startsWith(ssid) : actual.equals(ssid)))
                    return new String[]{"-2"};
                info = link(network, radio, detailed);
                if (info.length > 1 && !actual.isEmpty()) break;
                Thread.sleep(20);
            } while (SystemClock.elapsedRealtime() - start < timeoutMs);
            if (cancellation != null && cancellation.cancelled()) return new String[]{"-11"};
            if (callback.lost()) return new String[]{"-5"};
            if (SystemClock.elapsedRealtime() - start >= timeoutMs) return new String[]{"-4"};
            if (info.length <= 1) return new String[]{"-4"};
            if (info[1].isEmpty()) return new String[]{"-3"};
            int id = NEXT.incrementAndGet();
            SESSIONS.put(id, callback);
            release = false;
            String[] result = java.util.Arrays.copyOf(info, info.length + 1);
            result[info.length] = Integer.toString(id);
            return result;
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (InterruptedException e) { Thread.currentThread().interrupt(); return new String[]{"-11"}; }
        catch (IOException | RuntimeException e) { return new String[]{"-9"}; }
        finally { if (release) cm.unregisterNetworkCallback(callback); }
    }
    public static int close(int id) {
        if (BORROWED.remove(id) != null) return 0;
        ConnectivityManager.NetworkCallback cb = SESSIONS.remove(id);
        if (cb != null) ALLBlueNetBridge.connectivity().unregisterNetworkCallback(cb);
        return 0;
    }
}
