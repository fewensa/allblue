package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import io.allblue.jni.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;
import java.util.function.Predicate;

final class Net {
    private Net() {}
    static byte[] utf8(String value) { return value == null ? null : value.getBytes(StandardCharsets.UTF_8); }
    static String text(byte[] value) { return value == null ? null : new String(value, StandardCharsets.UTF_8); }

    private static final NetworkBinding DEFAULT = new NetworkBinding(null, 0, null, 0);
    private static NetworkBinding binding(NetworkBinding b) { return b == null ? DEFAULT : b; }

    static NetInfo snapshot(long token) {
        NetInfo[] result = new NetInfo[1];
        NetNative.channelNetInfo(token, (names, nums, response, keys, values) -> {
            String local = text(names[0]), remote = text(names[1]);
            result[0] = new NetInfo(local, local == null ? null : (int)nums[0], nums[2] == 0 ? null : nums[2],
                    remote, remote == null ? null : (int)nums[1], nums[3] == 0 ? null : nums[3]);
        });
        return result[0];
    }

    static long endpointOperation(TcpEndpoint e, long control, boolean interactive, int operation) {
        NetworkBinding b = binding(e.bind());
        TcpKeepalive k = e.keepalive();
        WifiHotspotConfig w = e.wifi();
        return NetNative.tcpEndpointOperation(utf8(e.host()), e.port(), Desktop.millis(e.connectTimeout()), e.noDelay(),
                k != null, k == null ? 0 : k.idleSeconds(), k == null ? 0 : k.intervalSeconds(),
                k == null ? 0 : k.retries(), e.receiveBufferSize(), e.sendBufferSize(), e.readBufferCapacity(), e.overflowPolicy().ordinal(),
                utf8(b.interfaceName()), b.interfaceIndex(), utf8(b.localIp()), b.networkHandle(),
                w == null ? null : utf8(w.ssid()), w != null && w.match() == SsidMatch.PREFIX,
                w == null ? null : utf8(w.passphrase()), w == null ? 0 : w.security().ordinal(),
                w != null && !w.joinOnce(), w == null ? 0 : Desktop.millis(w.timeout()), control, interactive, operation);
    }

    static long endpointOperation(UdpEndpoint e, long control, boolean interactive, int operation) {
        NetworkBinding b = binding(e.bind());
        WifiHotspotConfig w = e.wifi();
        return NetNative.udpEndpointOperation(utf8(e.remoteHost()), e.remotePort(), e.localPort(), e.broadcast(),
                utf8(e.multicastGroup()), e.maxDatagramSize(), utf8(b.interfaceName()), b.interfaceIndex(),
                utf8(b.localIp()), b.networkHandle(),
                w == null ? null : utf8(w.ssid()), w != null && w.match() == SsidMatch.PREFIX,
                w == null ? null : utf8(w.passphrase()), w == null ? 0 : w.security().ordinal(),
                w != null && !w.joinOnce(), w == null ? 0 : Desktop.millis(w.timeout()), control, interactive, operation);
    }

    static WatchSubscription discover(NetDiscoveryOptions options, Consumer<ALLBlueDevice> listener) {
        return discover(options, false, null, listener, () -> {}, failure -> {
            Thread current = Thread.currentThread();
            current.getUncaughtExceptionHandler().uncaughtException(current, failure);
        });
    }

    static WatchSubscription discover(NetDiscoveryOptions options, boolean interactive, Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        Objects.requireNonNull(listener);
        Objects.requireNonNull(onComplete);
        Objects.requireNonNull(onError);
        NetworkBinding b = binding(options.bind());
        int probes = options.udpProbes().size();
        int[] fields = new int[Math.multiplyExact(probes, 6)];
        byte[][] hosts = new byte[probes][], payloads = new byte[probes][];
        for (int i = 0; i < probes; ++i) {
            UdpProbeSpec p = options.udpProbes().get(i);
            fields[6*i] = p.target().ordinal();
            fields[6*i+1] = p.port();
            fields[6*i+2] = p.responsePort();
            fields[6*i+3] = (int)Desktop.millis(p.interval());
            fields[6*i+4] = (int)Desktop.millis(p.startAfter());
            fields[6*i+5] = p.maxHosts();
            hosts[i] = utf8(p.host());
            payloads[i] = p.payload();
        }
        byte[][] targets = new byte[options.tcpCandidates().size()][];
        int[] ports = new int[targets.length];
        for (int i = 0; i < targets.length; ++i) {
            TcpEndpoint candidate = options.tcpCandidates().get(i);
            targets[i] = utf8(candidate.host());
            ports[i] = candidate.port();
        }
        byte[][] services = options.mdnsServiceTypes().stream().map(Net::utf8).toArray(byte[][]::new);
        DiscoveryDelivery delivery = new DiscoveryDelivery(filter, listener, onComplete, onError,
                options.stopUdpOnFirstMatch() && filter != null);
        try {
            delivery.register(Desktop.call(() -> NetNative.discoverWithAccess(utf8(b.interfaceName()), b.interfaceIndex(),
                    utf8(b.localIp()), b.networkHandle(), hosts, payloads, fields, services, targets, ports,
                    utf8(options.mdnsDestination()), options.deduplicateResponses(), options.stopUdpOnFirstMatch(),
                    delivery.deferMatch, interactive, delivery)));
        } catch (RuntimeException error) {
            delivery.failStart(error);
            throw error;
        }
        return delivery.stop::run;
    }

    private static ALLBlueDevice discovered(byte[][] names, long[] nums, byte[] response, byte[][] keys, byte[][] values) {
        NetworkBinding link = new NetworkBinding(text(names[3]), nums[2], text(names[4]), nums[3]);
        List<NetDetail.TxtRecord> records = new ArrayList<>();
        for (int i = 0; i < keys.length; ++i) records.add(new NetDetail.TxtRecord(text(keys[i]), values[i]));
        NetProtocol protocol = NetProtocol.values()[(int)nums[1]];
        NetDetail detail = new NetDetail(text(names[0]), (int)nums[0], protocol, link,
                text(names[1]), text(names[2]), records, response, text(names[5]));
        String scheme = protocol == NetProtocol.TCP ? "tcp://" : "udp://";
        return new ALLBlueDevice(scheme + detail.host() + ":" + detail.port(),
                detail.serviceInstanceName() == null || detail.serviceInstanceName().isEmpty()
                        ? detail.hostname() : detail.serviceInstanceName(), Transport.NET, detail);
    }

    private static final class DiscoveryDelivery implements NetNative.Listener {
        private final Predicate<ALLBlueDevice> filter;
        private final Consumer<ALLBlueDevice> listener;
        private final Runnable onComplete;
        private final Consumer<Throwable> onError;
        private final boolean deferMatch;
        private final Delivery<Runnable> events = new Delivery<>(Runnable::run);
        private final CompletableFuture<Long> registration = new CompletableFuture<>();
        private final Runnable stop;
        private boolean stopped;
        private boolean accepted;

        DiscoveryDelivery(Predicate<ALLBlueDevice> filter, Consumer<ALLBlueDevice> listener,
                Runnable onComplete, Consumer<Throwable> onError, boolean deferMatch) {
            this.filter = filter;
            this.listener = listener;
            this.onComplete = onComplete;
            this.onError = onError;
            this.deferMatch = deferMatch;
            this.stop = events.subscription(this::unregister);
        }

        void register(long token) { registration.complete(token); }

        void failStart(RuntimeException error) {
            registration.completeExceptionally(error);
            events.stop();
        }

        private synchronized void unregister() {
            if (!stopped) {
                stopped = true;
                CoreNative.stop(registration.join());
            }
        }

        private synchronized boolean acknowledge() {
            if (stopped) return false;
            return Desktop.call(() -> {
                NetNative.acceptUdp(registration.join());
                return true;
            });
        }

        @Override public void receive(byte[][] names, long[] nums, byte[] response, byte[][] keys, byte[][] values) {
            ALLBlueDevice device = discovered(names, nums, response, keys, values);
            events.offer(() -> {
                NetDetail detail = (NetDetail)device.detail();
                boolean probe = detail.protocol() == NetProtocol.UDP && detail.serviceType() == null;
                try {
                    if ((probe && accepted) || (filter != null && !filter.test(device))) return;
                    if (probe && deferMatch) {
                        if (!acknowledge()) return;
                        accepted = true;
                    }
                    listener.accept(device);
                } catch (RuntimeException error) {
                    try { onError.accept(error); } finally { stop.run(); }
                }
            });
        }

        @Override public void finished(int status, byte[] diagnostic) {
            events.offer(() -> {
                try {
                    if (status == 0) onComplete.run();
                    else onError.accept(ALLBlueException.fromStatus(status, text(diagnostic)));
                } finally { stop.run(); }
            });
        }
    }
}
