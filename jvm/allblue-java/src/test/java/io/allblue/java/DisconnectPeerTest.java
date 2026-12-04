package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.TcpEndpoint;
import java.net.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class DisconnectPeerTest {
    @Test void tcpEofAndResetSurviveLocalCleanup() throws Exception {
        for (boolean reset : new boolean[]{false, true}) {
            try (ServerSocket server = new ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"));
                 ALLBlueChannel channel = ALLBlue.open(TcpEndpoint.builder("127.0.0.1", server.getLocalPort()).build());
                 Socket peer = server.accept()) {
                CompletableFuture<DisconnectReason> observed = new CompletableFuture<>();
                try (WatchSubscription watch = channel.watchState(state -> {
                    if (state == ConnectionState.DISCONNECTED) observed.complete(channel.disconnectReason());
                })) {
                    assertNull(channel.disconnectReason());
                    if (reset) {
                        peer.setSoLinger(true, 0);
                        peer.close();
                    } else {
                        peer.shutdownOutput();
                    }
                    DisconnectReason reason = observed.get(4, TimeUnit.SECONDS);
                    assertEquals(reset ? DisconnectReason.Kind.TRANSPORT_ERROR : DisconnectReason.Kind.PEER_CLOSED,
                            reason.kind());
                    if (reset) assertTrue(reason.diagnostic() instanceof ALLBlueException.Io);
                    channel.close();
                    assertEquals(reason.kind(), channel.disconnectReason().kind());
                }
            }
        }
    }
}
