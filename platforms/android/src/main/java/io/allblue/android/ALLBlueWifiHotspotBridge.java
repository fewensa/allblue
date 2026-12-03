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
    private static final AtomicInteger NEXT = new AtomicInteger();
    private static final ConcurrentHashMap<Integer, ConnectivityManager.NetworkCallback> SESSIONS =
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
        WifiInfo info = null;
        if (Build.VERSION.SDK_INT >= 29 && n != null) {
            NetworkCapabilities caps = ALLBlueNetBridge.connectivity().getNetworkCapabilities(n);
            if (caps != null && caps.getTransportInfo() instanceof WifiInfo)
                info = (WifiInfo) caps.getTransportInfo();
        }
        if (info == null) info = ALLBlueNetBridge.radio().getConnectionInfo();
        return info;
    }
    static String ssid(Network n) {
        WifiInfo info = wifiInfo(n);
        String name = info == null ? null : info.getSSID();
        if (name == null || WifiManager.UNKNOWN_SSID.equals(name)) return "";
        return name.length() >= 2 && name.startsWith("\"") && name.endsWith("\"")
            ? name.substring(1, name.length() - 1) : name;
    }
    private static String[] link(Network n, String name, boolean detailed) throws IOException {
        String[] result = ALLBlueNetBridge.link(n, name);
        if (!detailed || result.length == 1) return result;
        WifiInfo info = wifiInfo(n);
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
            return link(n, n == null ? "" : ssid(n), detailed);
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
        ArrayBlockingQueue<Network> available = new ArrayBlockingQueue<>(1);
        CountDownLatch done = new CountDownLatch(1);
        ConnectivityManager.NetworkCallback callback = new ConnectivityManager.NetworkCallback() {
            @Override public void onAvailable(Network n) { available.offer(n); done.countDown(); }
            @Override public void onUnavailable() { done.countDown(); }
        };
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
            while (!done.await(cancellation == null ? remaining : Math.min(remaining, 25), TimeUnit.MILLISECONDS)) {
                if (cancellation != null && cancellation.cancelled()) return new String[]{"-11"};
                remaining = timeoutMs - (SystemClock.elapsedRealtime() - start);
                if (remaining <= 0) return new String[]{"-4"};
            }
            Network network = available.poll();
            if (network == null) return new String[]{"-2"};
            String[] info;
            do {
                if (cancellation != null && cancellation.cancelled()) return new String[]{"-11"};
                String actual = ssid(network);
                info = link(network, actual.isEmpty() && !prefix ? ssid : actual, detailed);
                if (info.length > 1) break;
                Thread.sleep(20);
            } while (SystemClock.elapsedRealtime() - start < timeoutMs);
            if (info.length <= 1) return new String[]{"-4"};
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
        ConnectivityManager.NetworkCallback cb = SESSIONS.remove(id);
        if (cb != null) ALLBlueNetBridge.connectivity().unregisterNetworkCallback(cb);
        return 0;
    }
}
