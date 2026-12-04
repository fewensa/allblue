package io.allblue.java;

import io.allblue.core.ALLBlueException;
import io.allblue.core.NetworkBinding;
import io.allblue.core.SsidMatch;
import io.allblue.core.WifiHotspotConfig;
import io.allblue.jni.NativeResource;
import io.allblue.jni.NetNative;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicLong;

/** Lease for the process default used by new unbound sockets and DNS. */
public final class ProcessNetworkBinding implements AutoCloseable {
    private final AtomicLong handle;
    private final NativeResource owner;

    private ProcessNetworkBinding(long lease) {
        AtomicLong retained = new AtomicLong(lease);
        this.handle = retained;
        this.owner = new NativeResource(lease, ignored -> {}, ignored -> {
            long abandoned = retained.getAndSet(0);
            if (abandoned != 0) NetNative.processFree(abandoned);
        }, error -> ALLBlueException.fromStatus(error.code, error.getMessage()));
    }

    public static ProcessNetworkBinding acquire(NetworkBinding binding) {
        Objects.requireNonNull(binding, "binding");
        long lease = Desktop.call(() -> NetNative.processAcquire(Net.utf8(binding.interfaceName()),
                binding.interfaceIndex(), Net.utf8(binding.localIp()), binding.networkHandle()));
        return new ProcessNetworkBinding(lease);
    }

    public static ProcessNetworkBinding acquire(WifiHotspotConfig wifi) { return acquire(wifi, false); }

    public static ProcessNetworkBinding acquire(WifiHotspotConfig wifi, boolean interactive) {
        Objects.requireNonNull(wifi, "wifi");
        long lease = Desktop.call(() -> NetNative.processAcquireWifi(Net.utf8(wifi.ssid()),
                wifi.match() == SsidMatch.PREFIX, Net.utf8(wifi.passphrase()), wifi.security().ordinal(),
                !wifi.joinOnce(), Desktop.millis(wifi.timeout()), interactive));
        return new ProcessNetworkBinding(lease);
    }

    /** A failed restoration leaves the lease available for a retry. */
    @Override public synchronized void close() {
        if (handle.get() == 0) return;
        owner.configure(lease -> {
            NetNative.processRelease(lease);
            handle.set(0);
        });
        owner.close();
    }
}
