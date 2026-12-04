package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import io.allblue.jni.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.function.Consumer;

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
        NetworkBinding b = binding(options.bind());
        int probes = options.udpProbes().size();
        int[] fields = new int[Math.multiplyExact(probes, 4)];
        byte[][] hosts = new byte[probes][], payloads = new byte[probes][];
        for (int i = 0; i < probes; ++i) {
            UdpProbeSpec p = options.udpProbes().get(i);
            fields[4*i] = p.target().ordinal();
            fields[4*i+1] = p.port();
            fields[4*i+2] = p.responsePort();
            fields[4*i+3] = (int)Desktop.millis(p.interval());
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
        Delivery<ALLBlueDevice> delivery = new Delivery<>(listener);
        long token = Desktop.call(() -> NetNative.discover(utf8(b.interfaceName()), b.interfaceIndex(),
                utf8(b.localIp()), b.networkHandle(), hosts, payloads, fields, services, targets, ports,
                utf8(options.mdnsDestination()), options.deduplicateResponses(), (names, nums, response, keys, values) -> {
                    NetworkBinding link = new NetworkBinding(text(names[3]), nums[2], text(names[4]), nums[3]);
                    List<NetDetail.TxtRecord> records = new ArrayList<>();
                    for (int i = 0; i < keys.length; ++i) records.add(new NetDetail.TxtRecord(text(keys[i]), values[i]));
                    NetProtocol protocol = NetProtocol.values()[(int)nums[1]];
                    NetDetail detail = new NetDetail(text(names[0]), (int)nums[0], protocol, link,
                            text(names[1]), text(names[2]), records, response, text(names[5]));
                    String scheme = protocol == NetProtocol.TCP ? "tcp://" : "udp://";
                    delivery.offer(new ALLBlueDevice(scheme + detail.host() + ":" + detail.port(),
                            detail.serviceInstanceName() == null || detail.serviceInstanceName().isEmpty()
                                    ? detail.hostname() : detail.serviceInstanceName(), Transport.NET, detail));
                }));
        return delivery.subscription(() -> CoreNative.stop(token))::run;
    }
}
