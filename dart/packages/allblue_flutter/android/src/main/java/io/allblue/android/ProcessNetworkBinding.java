package io.allblue.android;

import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkRequest;
import android.net.NetworkCapabilities;
import android.os.Build;

/** Explicit process-default network lease for new sockets and OS name resolution. */
public final class ProcessNetworkBinding implements AutoCloseable {
    private static final ProcessNetworkOwner<Network> OWNER = new ProcessNetworkOwner<>(
        new ProcessNetworkOwner.Host<Network>() {
            private ConnectivityManager manager() { return ALLBlueNetBridge.connectivity(); }

            public Network current() {
                return Build.VERSION.SDK_INT >= 23 ? manager().getBoundNetworkForProcess()
                    : ConnectivityManager.getProcessDefaultNetwork();
            }
            public boolean available(Network network) { return manager().getNetworkCapabilities(network) != null; }
            public boolean bind(Network network) {
                return Build.VERSION.SDK_INT >= 23 ? manager().bindProcessToNetwork(network)
                    : ConnectivityManager.setProcessDefaultNetwork(network);
            }
            public Runnable watchLoss(Network target, Runnable lost) {
                ConnectivityManager cm = manager();
                ConnectivityManager.NetworkCallback callback = new ConnectivityManager.NetworkCallback() {
                    @Override public void onLost(Network network) {
                        if (target.equals(network)) lost.run();
                    }
                };
                NetworkRequest.Builder request = new NetworkRequest.Builder();
                if (Build.VERSION.SDK_INT >= 30) request.clearCapabilities();
                else request.removeCapability(NetworkCapabilities.NET_CAPABILITY_TRUSTED)
                    .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_RESTRICTED)
                    .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN);
                cm.registerNetworkCallback(request.build(), callback);
                return () -> cm.unregisterNetworkCallback(callback);
            }
        });

    private int lease;
    private ProcessNetworkBinding(int lease) { this.lease = lease; }

    /** Android 21+ callers may pass a Network returned by ConnectivityManager. */
    public static ProcessNetworkBinding acquire(Network network) {
        int result = OWNER.acquire(network);
        if (result < 0) throw new IllegalStateException("Process network acquisition failed (" + result + ")");
        return new ProcessNetworkBinding(result);
    }

    @Override public synchronized void close() {
        int result = OWNER.release(lease);
        if (result < 0) throw new IllegalStateException("Process network restoration failed (" + result + ")");
        lease = 0;
    }

    // JNI returns a positive lease token, or an ABI status. Network handles arrived in API 23.
    public static int acquireHandle(long handle) {
        if (Build.VERSION.SDK_INT < 23) return -7;
        if (handle == 0) return -1;
        try { return OWNER.acquire(Network.fromNetworkHandle(handle)); }
        catch (IllegalArgumentException ex) { return -1; }
        catch (SecurityException ex) { return -3; }
        catch (RuntimeException ex) { return -9; }
    }

    public static int releaseHandle(int lease) {
        try { return OWNER.release(lease); }
        catch (SecurityException ex) { return -3; }
        catch (RuntimeException ex) { return -9; }
    }
}
