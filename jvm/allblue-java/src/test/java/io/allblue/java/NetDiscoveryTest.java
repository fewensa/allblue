package io.allblue.java;

import io.allblue.core.*;
import java.net.*;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class NetDiscoveryTest {
    private static final String HOST = "127.0.0.1";
    private static final byte[] QUERY = {42}, VALID = {3};

    @Test void boundedDiscoveryKeepsOnlyAcceptedReplies() throws Exception {
        NetInterface link = ALLBlueNet.interfaces().stream()
                .filter(row -> HOST.equals(row.binding().localIp())).findFirst()
                .orElseThrow(() -> new AssertionError("Missing loopback interface"));
        assertEquals(NetInterface.Kind.LOOPBACK, link.kind());
        assertTrue(link.prefixLength() <= 32);
        try (DatagramSocket first = peer(); DatagramSocket second = peer(); DatagramSocket late = peer()) {
            NetDiscoveryOptions options = new NetDiscoveryOptions(link.binding(),
                    Arrays.asList(probe(first, 0), probe(second, 100), probe(late, 800)),
                    Collections.emptyList(), Collections.emptyList(), null, true, true);
            List<ALLBlueDevice> results = new ArrayList<>();
            CompletableFuture<Void> done = new CompletableFuture<>();
            try (WatchSubscription scan = ALLBlue.discover(options, true,
                    device -> Arrays.equals(((NetDetail)device.detail()).rawProbeResponse(), VALID),
                    results::add, () -> done.complete(null), done::completeExceptionally)) {
                reply(first, new byte[]{2});
                reply(second, VALID);
                done.get(3, TimeUnit.SECONDS);
                assertEquals(1, results.size());
                assertEquals(second.getLocalPort(), ((NetDetail)results.get(0).detail()).port());
                late.setSoTimeout(900);
                assertThrows(SocketTimeoutException.class, () -> late.receive(new DatagramPacket(new byte[8], 8)));
            }
        }
    }

    private static DatagramSocket peer() throws Exception {
        DatagramSocket peer = new DatagramSocket(0, InetAddress.getByName(HOST));
        peer.setSoTimeout(3000);
        return peer;
    }

    private static UdpProbeSpec probe(DatagramSocket peer, int delay) {
        return new UdpProbeSpec(peer.getLocalPort(), QUERY, UdpProbeTarget.HOST_SWEEP, HOST + "/32",
                Duration.ofMillis(100), 0, Duration.ofMillis(delay), 1);
    }

    private static void reply(DatagramSocket peer, byte[] result) throws Exception {
        DatagramPacket request = new DatagramPacket(new byte[8], 8);
        peer.receive(request);
        assertArrayEquals(QUERY, Arrays.copyOf(request.getData(), request.getLength()));
        peer.send(new DatagramPacket(result, result.length, request.getSocketAddress()));
    }
}
