package io.allblue.android;

import android.content.Context;
import android.net.*;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import java.io.IOException;
import java.net.Inet4Address;
import java.net.NetworkInterface;
import java.net.SocketException;

/** Per-network services for raw LAN sockets. */
public final class ALLBlueNetBridge {
    private ALLBlueNetBridge() {}
    static Context context() { return ALLBlueAndroidHost.requireContext(); }
    static ConnectivityManager connectivity() {
        return (ConnectivityManager) context().getSystemService(Context.CONNECTIVITY_SERVICE);
    }
    static WifiManager radio() {
        return (WifiManager) context().getSystemService(Context.WIFI_SERVICE);
    }
    static Network wifiNetwork() {
        ConnectivityManager cm = connectivity();
        for (Network n : cm.getAllNetworks()) {
            NetworkCapabilities caps = cm.getNetworkCapabilities(n);
            if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return n;
        }
        return null;
    }
    static String[] link(Network network, String ssid) throws SocketException {
        if (network == null) return new String[]{"0"};
        LinkProperties props = connectivity().getLinkProperties(network);
        if (props == null || props.getInterfaceName() == null) return new String[]{"0"};
        NetworkInterface iface = NetworkInterface.getByName(props.getInterfaceName());
        if (iface == null) return new String[]{"0"};
        String gateway = "";
        for (RouteInfo route : props.getRoutes()) {
            if (route.isDefaultRoute() && route.getGateway() instanceof Inet4Address) {
                gateway = route.getGateway().getHostAddress();
                break;
            }
        }
        for (LinkAddress addr : props.getLinkAddresses()) {
            if (addr.getAddress() instanceof Inet4Address) {
                return new String[]{"0", ssid, props.getInterfaceName(), Integer.toString(iface.getIndex()),
                    addr.getAddress().getHostAddress(), Integer.toString(addr.getPrefixLength()), gateway,
                    Build.VERSION.SDK_INT >= 23 ? Long.toString(network.getNetworkHandle()) : ""};
            }
        }
        return new String[]{"0"};
    }
    /** Bind an existing fd while retaining the native owner's lifetime. */
    public static int bindSocket(Network network, int fd) {
        if (Build.VERSION.SDK_INT < 23) return -7;
        try (ParcelFileDescriptor copy = ParcelFileDescriptor.fromFd(fd)) {
            network.bindSocket(copy.getFileDescriptor());
            return 0;
        } catch (SecurityException e) { return -3; }
        catch (IOException | RuntimeException e) { return -9; }
    }
    private static WifiManager.MulticastLock multicast;
    private static WifiManager.WifiLock wifi;
    private static int users;
    public static synchronized int acquireLocks() {
        try {
            if (users == 0) {
                multicast = radio().createMulticastLock("allblue-net");
                wifi = radio().createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "allblue-net");
                multicast.acquire();
                try { wifi.acquire(); } catch (RuntimeException e) { multicast.release(); throw e; }
            }
            users++;
            return 0;
        } catch (SecurityException e) { return -3; }
        catch (RuntimeException e) { return -9; }
    }
    public static synchronized void releaseLocks() {
        if (users > 0 && --users == 0) {
            try { wifi.release(); } finally { multicast.release(); }
        }
    }
}
