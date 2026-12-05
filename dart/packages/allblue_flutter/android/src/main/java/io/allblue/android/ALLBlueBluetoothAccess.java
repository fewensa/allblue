package io.allblue.android;

import android.app.Activity;
import android.app.FragmentManager;
import android.bluetooth.BluetoothAdapter;
import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.net.ConnectivityManager;
import android.net.InetAddresses;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.RouteInfo;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import java.net.InetAddress;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/** Permission preparation for native and Flutter hosts. Called from a worker thread. */
public final class ALLBlueBluetoothAccess {
    static final int READY = 0, NEEDED = 1, OFF = 4, DENIED = 5, UNSUPPORTED = 6,
            OPERATION = 7, UNKNOWN = 8, CANCELLED = 9, CONFIGURATION = 11, UNAVAILABLE = 12;
    static final int PENDING = -1;
    private static final int LOCAL_NETWORK = 5, API_LOCAL_NETWORK = 37;
    private static final String LOCAL_NETWORK_PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK";
    private static final Map<Integer, Request> requests = new LinkedHashMap<>();
    private static int nextTicket;
    private static Request active;

    private ALLBlueBluetoothAccess() {}

    private static final class Request {
        final int ticket;
        final String nonce = UUID.randomUUID().toString();
        final int operation, transport;
        final String target;
        final Activity activity;
        int callers = 1, result = PENDING;
        boolean dialogStarted;
        Request(int op, int t, String id, Activity a) {
            do { nextTicket = nextTicket == Integer.MAX_VALUE ? 1 : nextTicket + 1; }
            while (requests.containsKey(nextTicket));
            ticket = nextTicket;
            operation = op;
            transport = t;
            target = id;
            activity = a;
        }
    }

    private static ALLBlueAndroidHost.PermissionPreflightResult check(int op, int transport) {
        if (transport == 1) {
            return op == 1 ? ALLBlueAndroidHost.preflightBleScan() : ALLBlueAndroidHost.preflightBleConnect();
        }
        return op == 1 ? ALLBlueAndroidHost.preflightClassicDiscover() : ALLBlueAndroidHost.preflightClassicConnect();
    }

    private static int observeLocalNetwork(Context context) {
        if (context == null) return CONFIGURATION;
        boolean enforced = localNetworkEnforced(context);
        String permission = enforced ? LOCAL_NETWORK_PERMISSION : android.Manifest.permission.INTERNET;
        if (context.checkPermission(permission, android.os.Process.myPid(), android.os.Process.myUid())
                == PackageManager.PERMISSION_GRANTED) return READY;
        if (!enforced) return CONFIGURATION;
        try {
            PackageInfo pkg = context.getPackageManager()
                    .getPackageInfo(context.getPackageName(), PackageManager.GET_PERMISSIONS);
            return pkg.requestedPermissions != null
                    && Arrays.asList(pkg.requestedPermissions).contains(permission) ? NEEDED : CONFIGURATION;
        } catch (PackageManager.NameNotFoundException e) {
            return CONFIGURATION;
        }
    }

    private static boolean localNetworkEnforced(Context context) {
        return ALLBlueAndroidHost.currentSdkInt() >= API_LOCAL_NETWORK
                && context.getApplicationInfo().targetSdkVersion >= API_LOCAL_NETWORK;
    }

    /** Passive gate for raw LAN operations. An empty address means a known LAN operation. */
    public static int lanAllowed(String address, long networkHandle) {
        return permitsLan(address, networkHandle) ? 1 : 0;
    }

    private static boolean permitsLan(String address, long networkHandle) {
        Context context = ALLBlueAndroidHost.getContextOrNull();
        if (context == null || !localNetworkEnforced(context) || observeLocalNetwork(context) == READY) return true;
        if (address.isEmpty()) return false;
        try {
            InetAddress peer = InetAddresses.parseNumericAddress(address);
            if (peer.isLoopbackAddress() || peer.isAnyLocalAddress()) return true;
            if (peer.isLinkLocalAddress() || peer.isMulticastAddress() || address.equals("255.255.255.255")) return false;
            ConnectivityManager cm = (ConnectivityManager) context.getSystemService(Context.CONNECTIVITY_SERVICE);
            if (cm == null) return true;
            Network network = networkHandle != 0 ? Network.fromNetworkHandle(networkHandle) : cm.getBoundNetworkForProcess();
            if (network == null) network = cm.getActiveNetwork();
            if (network == null) return true;
            NetworkCapabilities caps = cm.getNetworkCapabilities(network);
            LinkProperties link = cm.getLinkProperties(network);
            if (caps == null || link == null || caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
                    || !(caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
                    || caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))) return true;
            RouteInfo selected = null;
            for (RouteInfo route : link.getRoutes()) {
                if (route.getDestination().contains(peer) && (selected == null
                        || route.getDestination().getPrefixLength() > selected.getDestination().getPrefixLength())) {
                    selected = route;
                }
            }
            return selected == null || selected.isDefaultRoute() || selected.hasGateway();
        } catch (SecurityException | IllegalArgumentException e) {
            // With no visible route, the operating system remains authoritative.
            return true;
        }
    }

    private static int observe(int op, int transport) {
        Context context = ALLBlueAndroidHost.getContextOrNull();
        if (op == LOCAL_NETWORK) return observeLocalNetwork(context);
        if (context == null) return CONFIGURATION;
        PackageManager pm = context.getPackageManager();
        if (pm == null) return UNKNOWN;
        String feature = transport == 1 ? PackageManager.FEATURE_BLUETOOTH_LE : PackageManager.FEATURE_BLUETOOTH;
        if (!pm.hasSystemFeature(feature)) return UNSUPPORTED;
        ALLBlueAndroidHost.PermissionPreflightResult preflight = check(op, transport);
        if (!preflight.isGranted()) {
            try {
                PackageInfo pkg = pm.getPackageInfo(context.getPackageName(), PackageManager.GET_PERMISSIONS);
                List<String> declared = pkg.requestedPermissions == null
                        ? java.util.Collections.emptyList() : Arrays.asList(pkg.requestedPermissions);
                return declared.containsAll(preflight.getMissingPermissions()) ? NEEDED : CONFIGURATION;
            } catch (PackageManager.NameNotFoundException e) {
                return CONFIGURATION;
            }
        }
        BluetoothAdapter adapter = ALLBlueAndroidHost.getBluetoothAdapter();
        if (adapter == null) return UNAVAILABLE;
        // API 31+ allows scanning with SCAN alone. Reading adapter power may need CONNECT.
        // Leave the final power check to the scan if the host only granted SCAN.
        try { return adapter.isEnabled() ? READY : OFF; }
        catch (SecurityException e) { return op == 1 && transport == 1 ? OPERATION : NEEDED; }
    }

    /** Immediate outcomes use -(1+status). Positive tickets are retained until release. */
    public static synchronized int begin(int operation, int transport, String target, boolean interactive) {
        int state = observe(operation, transport);
        if (state != NEEDED || !interactive) return -1 - state;
        Activity activity = ALLBlueAndroidHost.getCurrentActivityOrNull();
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            return -1 - (operation == LOCAL_NETWORK ? UNAVAILABLE : CONFIGURATION);
        }
        if (Build.VERSION.SDK_INT < 23 || Looper.myLooper() == Looper.getMainLooper()) return -1 - UNAVAILABLE;
        for (Request r : requests.values()) {
            if (r.callers > 0 && r.result == PENDING && r.activity == activity && r.operation == operation &&
                    r.transport == transport && r.target.equals(target)) {
                r.callers++;
                return r.ticket;
            }
        }
        Request r = new Request(operation, transport, target, activity);
        requests.put(r.ticket, r);
        schedule();
        return r.ticket;
    }

    private static void schedule() {
        if (active != null) return;
        for (Request r : requests.values()) {
            if (r.result != PENDING) continue;
            active = r;
            new Handler(Looper.getMainLooper()).post(() -> launch(r));
            return;
        }
    }

    private static synchronized void launch(Request r) {
        if (active != r || requests.get(r.ticket) != r) return;
        int state = observe(r.operation, r.transport);
        if (state != NEEDED) { finish(r, state); return; }
        if (r.activity != ALLBlueAndroidHost.getCurrentActivityOrNull() || r.activity.isDestroyed() ||
                r.activity.isFinishing()) { finish(r, CANCELLED); return; }
        try {
            FragmentManager fm = r.activity.getFragmentManager();
            fm.beginTransaction().add(ALLBluePermissionFragment.create(r.ticket, r.nonce),
                    "io.allblue.permission." + r.nonce).commit();
        } catch (IllegalStateException e) { finish(r, UNAVAILABLE); }
    }

    static synchronized String[] permissions(int ticket, String nonce) {
        Request r = requests.get(ticket);
        if (r == null || r != active || r.result != PENDING || !r.nonce.equals(nonce)) return null;
        if (r.callers == 0) return null;
        String[] permissions = r.operation == LOCAL_NETWORK
                ? (observe(r.operation, r.transport) == NEEDED
                    ? new String[] { LOCAL_NETWORK_PERMISSION } : new String[0])
                : check(r.operation, r.transport).getMissingPermissionsArray();
        r.dialogStarted = permissions.length != 0;
        return permissions;
    }

    static synchronized void completed(int ticket, String nonce, int outcome) {
        Request r = requests.get(ticket);
        if (r == null || r.result != PENDING || !r.nonce.equals(nonce)) return;
        finish(r, outcome == READY ? observe(r.operation, r.transport) : outcome);
    }

    private static void finish(Request r, int outcome) {
        r.result = outcome;
        if (r.callers == 0) requests.remove(r.ticket);
        if (active == r) active = null;
        ALLBlueBluetoothAccess.class.notifyAll();
        schedule();
    }

    public static synchronized int poll(int ticket, int waitMs) {
        Request r = requests.get(ticket);
        if (r == null) return CANCELLED;
        if (r.result == PENDING && waitMs > 0) {
            try { ALLBlueBluetoothAccess.class.wait(Math.min(waitMs, 100)); }
            catch (InterruptedException e) { Thread.currentThread().interrupt(); return CANCELLED; }
        }
        return r.result;
    }

    public static synchronized void release(int ticket) {
        Request r = requests.get(ticket);
        if (r == null || --r.callers != 0) return;
        // Android owns a visible dialog. Keep its slot until the OS callback or Activity detach.
        if (r.result == PENDING && r.dialogStarted) return;
        requests.remove(ticket);
        if (r.result == PENDING) finish(r, CANCELLED);
    }

    static synchronized void detach(Activity activity) {
        for (Request r : requests.values()) {
            if (r.activity == activity && r.result == PENDING) r.result = CANCELLED;
        }
        java.util.Iterator<Request> retired = requests.values().iterator();
        while (retired.hasNext()) {
            Request r = retired.next();
            if (r.activity == activity && r.callers == 0) retired.remove();
        }
        if (active != null && active.activity == activity) active = null;
        ALLBlueBluetoothAccess.class.notifyAll();
        schedule();
    }
}
