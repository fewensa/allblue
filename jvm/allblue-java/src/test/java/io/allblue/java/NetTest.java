package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import java.io.DataInputStream;
import java.net.*;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class NetTest {
    @Test void localNetworkIsUnsupportedOutsideAnAppHost() throws Exception {
        AccessRequest request = AccessRequest.localNetwork();
        AccessResult status = ALLBlue.accessStatus(request);
        AccessResult result = ALLBlue.requestAccessAsync(request).get(2, TimeUnit.SECONDS);
        assertEquals(AccessStatus.UNSUPPORTED, status.status());
        assertEquals(AccessStatus.UNSUPPORTED, result.status());
        assertNull(status.endpoint());
        assertNull(result.endpoint());
    }

    private static final String LOCAL = "127.0.0.1";
    private static final Duration TIME = Duration.ofSeconds(4);
    private static final NetworkBinding BIND = new NetworkBinding(null, 0, LOCAL, 0);

    private static ServerSocket tcp() throws Exception {
        ServerSocket server = new ServerSocket(0, 1, InetAddress.getByName(LOCAL));
        server.setSoTimeout((int)TIME.toMillis());
        return server;
    }
    private static DatagramSocket udp() throws Exception {
        DatagramSocket socket = new DatagramSocket(0, InetAddress.getByName(LOCAL));
        socket.setSoTimeout((int)TIME.toMillis());
        return socket;
    }
    private static void reply(DatagramSocket peer, byte[] request, byte[] response) throws Exception {
        DatagramPacket packet = new DatagramPacket(new byte[128], 128);
        peer.receive(packet);
        assertArrayEquals(request, Arrays.copyOf(packet.getData(), packet.getLength()));
        peer.send(new DatagramPacket(response, response.length, packet.getSocketAddress()));
    }

    @Test void sharedHotspot() {
        String port = System.getenv("ALLBLUE_HOTSPOT_TCP_PORT");
        org.junit.jupiter.api.Assumptions.assumeTrue(port != null, "requires scripts/test-hotspot-open.py");
        WifiHotspotConfig wifi = new WifiHotspotConfig("Printer", SsidMatch.EXACT, null, WifiSecurity.OPEN, true, TIME);
        TcpEndpoint tcpTarget = TcpEndpoint.builder(LOCAL, Integer.parseInt(port)).wifi(wifi).build();
        UdpEndpoint udpTarget = UdpEndpoint.builder(LOCAL,
                Integer.parseInt(System.getenv("ALLBLUE_HOTSPOT_UDP_PORT"))).wifi(wifi).build();
        assertEquals(AccessStatus.REQUIRES_OPERATION, ALLBlue.accessStatus(AccessRequest.open(tcpTarget)).status());
        try (ALLBlueChannel tcp = ALLBlue.open(tcpTarget, true, null)) {
            AccessResult access = ALLBlue.requestAccess(AccessRequest.open(udpTarget));
            assertEquals(AccessStatus.READY, access.status());
            assertSame(udpTarget, access.endpoint());
            try (ALLBlueChannel udp = ALLBlue.open(access.endpoint(), false, null)) {
                tcp.write(new byte[]{'T'});
                tcp.close();
                udp.write(new byte[]{'U'});
            }
        }
    }

    @Test void hotspotAndBindingConflict() {
        WifiHotspotConfig wifi = new WifiHotspotConfig("Printer", SsidMatch.EXACT, null,
                WifiSecurity.OPEN, true, TIME);
        for (Endpoint ep : Arrays.asList(TcpEndpoint.builder(LOCAL, 9100).wifi(wifi).bind(BIND).build(),
                UdpEndpoint.builder(LOCAL, 9101).wifi(wifi).bind(BIND).build())) {
            assertThrows(ALLBlueException.InvalidArgument.class, () -> ALLBlue.open(ep));
        }
    }

    @Test void observedTcpAddresses() throws Exception {
        try (ServerSocket server = tcp();
             ALLBlueChannel channel = ALLBlue.open(TcpEndpoint.builder(LOCAL, server.getLocalPort()).bind(BIND).build());
             Socket peer = server.accept()) {
            NetInfo info = channel.netInfo();
            assertEquals(peer.getInetAddress().getHostAddress(), info.localIp());
            assertEquals(peer.getPort(), info.localPort().intValue());
            assertEquals(peer.getLocalAddress().getHostAddress(), info.remoteIp());
            assertEquals(peer.getLocalPort(), info.remotePort().intValue());
            channel.close();
            assertSame(info, channel.netInfo());
        }
    }

    @Test void delayedBurstWithOpenPeer() throws Exception { burst(false); }
    @Test void delayedBurstWithHalfClosedPeer() throws Exception { burst(true); }

    private void burst(boolean halfClose) throws Exception {
        byte[] expected = new byte[1_048_576];
        new Random(168).nextBytes(expected);
        try (ServerSocket server = tcp();
             ALLBlueChannel channel = ALLBlue.open(TcpEndpoint.builder(LOCAL, server.getLocalPort()).build());
             Socket peer = server.accept()) {
            CountDownLatch started = new CountDownLatch(1);
            CompletableFuture<Void> writer = CompletableFuture.runAsync(() -> {
                started.countDown();
                try {
                    peer.getOutputStream().write(expected);
                    if (halfClose) peer.shutdownOutput();
                } catch (java.io.IOException e) { throw new CompletionException(e); }
            });
            assertTrue(started.await(4, TimeUnit.SECONDS));
            Thread.sleep(500);
            byte[] received = new byte[expected.length];
            int offset = 0;
            while (offset < received.length) {
                int n = channel.read(received, offset, Math.min(16384, received.length - offset), TIME);
                assertTrue(n > 0);
                offset += n;
            }
            assertArrayEquals(expected, received);
            writer.get(4, TimeUnit.SECONDS);
        }
    }

    @Test void resetReportsIoErrorAndHalfCloseReportsEof() throws Exception {
        for (boolean reset : new boolean[]{true, false}) {
            CompletableFuture<Throwable> failure = new CompletableFuture<>();
            try (ServerSocket server = tcp();
                 ALLBlueChannel channel = ALLBlue.open(TcpEndpoint.builder(LOCAL, server.getLocalPort()).build());
                 Socket peer = server.accept();
                 WatchSubscription watch = channel.watchPackets(ignored -> {}, failure::complete)) {
                if (reset) {
                    peer.setSoLinger(true, 0);
                    peer.close();
                    Throwable error = failure.get(4, TimeUnit.SECONDS);
                    assertTrue(error instanceof ALLBlueException.Io, error.toString());
                    assertThrows(ALLBlueException.Io.class, () -> channel.read(1, TIME));
                } else {
                    peer.shutdownOutput();
                    assertEquals(-1, channel.asInputStream(TIME).read());
                    channel.checkTerminalError();
                    assertFalse(failure.isDone());
                }
            }
        }
    }

    @Test void tcpDuplex() throws Exception {
        try (ServerSocket server = tcp();
             ALLBlueChannel channel = ALLBlue.open(TcpEndpoint.builder(LOCAL, server.getLocalPort()).build());
             Socket peer = server.accept()) {
            peer.setSoTimeout((int)TIME.toMillis());
            byte[] data = {3, 0, 1}, received = new byte[data.length];
            channel.write(data);
            new DataInputStream(peer.getInputStream()).readFully(received);
            assertArrayEquals(data, received);
            peer.getOutputStream().write(received);
            assertArrayEquals(data, channel.readExact(data.length, TIME));
        }
    }

    @Test void udpDatagrams() throws Exception {
        BlockingQueue<ALLBluePacket> frames = new LinkedBlockingQueue<>();
        try (DatagramSocket peer = udp();
             ALLBlueChannel channel = ALLBlue.open(UdpEndpoint.builder(LOCAL, peer.getLocalPort()).build());
             WatchSubscription watcher = channel.watchPackets(frames::add)) {
            for (byte[] bytes : new byte[][]{{1, 0, 3}, {4, 5}}) {
                channel.write(bytes);
                reply(peer, bytes, bytes);
                ALLBluePacket frame = frames.poll(TIME.toMillis(), TimeUnit.MILLISECONDS);
                assertNotNull(frame);
                assertArrayEquals(bytes, frame.data());
                assertEquals(PacketKind.DATA, frame.kind());
                assertEquals(LOCAL, frame.remoteIp());
                assertEquals(Integer.valueOf(peer.getLocalPort()), frame.remotePort());
                assertEquals(LOCAL + ":" + peer.getLocalPort(), frame.source());
            }
        }
    }

    @Test void tcpCandidate() throws Exception {
        CompletableFuture<ALLBlueDevice> found = new CompletableFuture<>();
        try (ServerSocket server = tcp()) {
            TcpEndpoint candidate = TcpEndpoint.builder(LOCAL, server.getLocalPort()).build();
            NetDiscoveryOptions options = new NetDiscoveryOptions(BIND, Collections.emptyList(), Collections.emptyList(),
                    Collections.singletonList(candidate), null);
            try (WatchSubscription scan = ALLBlue.discover(options, found::complete)) {
                TcpEndpoint endpoint = (TcpEndpoint)found.get(TIME.toMillis(), TimeUnit.MILLISECONDS).toEndpoint();
                assertEquals(LOCAL, endpoint.host());
                assertEquals(server.getLocalPort(), endpoint.port());
            }
        }
    }

    @Test void distinctAndRepeatedRepliesOnFixedLocalPort() throws Exception {
        for (boolean deduplicate : new boolean[]{true, false}) {
            try (DatagramSocket peer = udp()) {
                int localPort;
                try (DatagramSocket reservation = udp()) { localPort = reservation.getLocalPort(); }
                UdpProbeSpec probe = new UdpProbeSpec(peer.getLocalPort(), new byte[]{9},
                        UdpProbeTarget.UNICAST, LOCAL, TIME, localPort);
                BlockingQueue<byte[]> replies = new LinkedBlockingQueue<>();
                NetDiscoveryOptions options = new NetDiscoveryOptions(BIND, Arrays.asList(probe, probe),
                        Collections.emptyList(), Collections.emptyList(), null, deduplicate);
                try (WatchSubscription scan = ALLBlue.discover(options,
                        dev -> replies.add(((NetDetail)dev.detail()).rawProbeResponse()))) {
                    DatagramPacket query = new DatagramPacket(new byte[64], 64);
                    peer.receive(query);
                    assertEquals(probe.localPort(), query.getPort());
                    for (byte[] reply : new byte[][]{{0}, {1, 2}, {1, 2}, {3}}) {
                        peer.send(new DatagramPacket(reply, reply.length, query.getSocketAddress()));
                    }
                    assertArrayEquals(new byte[]{0}, replies.poll(4, TimeUnit.SECONDS));
                    assertArrayEquals(new byte[]{1, 2}, replies.poll(4, TimeUnit.SECONDS));
                    if (!deduplicate) assertArrayEquals(new byte[]{1, 2}, replies.poll(4, TimeUnit.SECONDS));
                    assertArrayEquals(new byte[]{3}, replies.poll(4, TimeUnit.SECONDS));
                }
            }
        }
    }

    @Test void udpProbe() throws Exception {
        byte[] query = {0, 1}, response = {4, 0, 2};
        CompletableFuture<ALLBlueDevice> found = new CompletableFuture<>();
        try (DatagramSocket peer = udp()) {
            UdpProbeSpec probe = new UdpProbeSpec(peer.getLocalPort(), query, UdpProbeTarget.UNICAST, LOCAL, TIME, 0);
            NetDiscoveryOptions options = new NetDiscoveryOptions(BIND, Collections.singletonList(probe),
                    Collections.emptyList(), Collections.emptyList(), null);
            try (WatchSubscription scan = ALLBlue.discover(options, found::complete)) {
                reply(peer, query, response);
                ALLBlueDevice device = found.get(TIME.toMillis(), TimeUnit.MILLISECONDS);
                assertArrayEquals(response, ((NetDetail)device.detail()).rawProbeResponse());
                assertEquals(peer.getLocalPort(), ((UdpEndpoint)device.toEndpoint()).remotePort());
            }
        }
    }
}
