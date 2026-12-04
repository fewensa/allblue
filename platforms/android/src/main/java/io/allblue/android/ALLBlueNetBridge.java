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
import java.net.InterfaceAddress;
import java.util.ArrayList;
import java.util.Collections;

/** Per-network services for raw LAN sockets. */
public final class ALLBlueNetBridge {
    private ALLBlueNetBridge() {}
    static Context context() { return ALLBlueAndroidHost.requireContext(); }
    static ConnectivityManager connectivity() {
        return (ConnectivityManager) context().getSystemService(Context.CONNECTIVITY_SERVICE);
    }
    static WifiManager radio() {
        return (WifiManager) context().getApplicationContext().getSystemService(Context.WIFI_SERVICE);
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
    public static String[] interfaces() { return interfaces(false); }
    public static String[] interfacesDetailed() { return interfaces(true); }

    private static String kind(NetworkCapabilities caps) {
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) return "tunnel";
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return "wifi";
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) return "ethernet";
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) return "cellular";
        return "unknown";
    }
    private static String[] interfaces(boolean detailed) {
        try {
            ArrayList<String> rows = new ArrayList<>();
            rows.add("0");
            java.util.Map<String, String[]> networks = new java.util.HashMap<>();
            if (detailed) {
                try {
                    ConnectivityManager cm = connectivity();
                    for (Network network : cm.getAllNetworks()) {
                        LinkProperties link = cm.getLinkProperties(network);
                        NetworkCapabilities caps = cm.getNetworkCapabilities(network);
                        if (link != null && caps != null && link.getInterfaceName() != null) {
                            String name = link.getInterfaceName();
                            // Multiple network handles can refer to the same interface.
                            // Refuse to claim either handle when the interface alone is ambiguous.
                            String handle = Build.VERSION.SDK_INT >= 23 && !networks.containsKey(name)
                                ? Long.toString(network.getNetworkHandle()) : "";
                            networks.put(name, new String[]{kind(caps), handle});
                        }
                    }
                } catch (SecurityException unavailable) { /* Interface addresses remain observable. */ }
            }
            for (NetworkInterface iface : Collections.list(NetworkInterface.getNetworkInterfaces())) {
                if (!iface.isUp()) continue;
                for (InterfaceAddress link : iface.getInterfaceAddresses()) {
                    String address = link.getAddress().getHostAddress();
                    int scope = address.indexOf('%');
                    rows.add(iface.getName());
                    rows.add(Integer.toString(iface.getIndex()));
                    rows.add(scope < 0 ? address : address.substring(0, scope));
                    rows.add(Short.toString(link.getNetworkPrefixLength()));
                    rows.add(link.getBroadcast() == null ? "" : link.getBroadcast().getHostAddress());
                    if (detailed) {
                        String[] metadata = networks.get(iface.getName());
                        rows.add(iface.isLoopback() ? "loopback" : metadata == null ? "unknown" : metadata[0]);
                        rows.add(metadata == null ? "" : metadata[1]);
                    }
                }
            }
            return rows.toArray(new String[0]);
        } catch (SecurityException e) { return new String[]{"-3"}; }
        catch (SocketException e) { return new String[]{"-9"}; }
    }
    public static int bindSocket(long handle, int fd) {
        if (Build.VERSION.SDK_INT < 23) return -7;
        try { return bindSocket(Network.fromNetworkHandle(handle), fd); }
        catch (IllegalArgumentException e) { return -1; }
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
    private static final MulticastOwner multicast = new MulticastOwner(() -> {
        WifiManager.MulticastLock lock = radio().createMulticastLock("allblue-net");
        lock.acquire();
        return lock::release;
    });

    public static int acquireLocks() {
        try { multicast.acquire(); return 0; }
        catch (SecurityException e) { return -3; }
        catch (RuntimeException e) { return -9; }
    }

    public static void releaseLocks() { multicast.release(); }
}
