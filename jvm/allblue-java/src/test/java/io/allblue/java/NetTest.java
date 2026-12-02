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
                assertArrayEquals(bytes, frames.poll(TIME.toMillis(), TimeUnit.MILLISECONDS).data());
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
