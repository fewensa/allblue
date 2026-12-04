package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import java.net.*;
import java.time.Duration;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class OpenRetryTest {
    private static TcpEndpoint endpoint(int port) {
        return TcpEndpoint.builder("127.0.0.1", port).build();
    }

    private static int unusedPort() throws Exception {
        try (ServerSocket socket = new ServerSocket(0, 1, InetAddress.getLoopbackAddress())) {
            return socket.getLocalPort();
        }
    }

    @Test void delayedListenerExchangesBytesThroughTheRetriedChannel() throws Exception {
        int port = unusedPort();
        TcpEndpoint target = endpoint(port);
        assertThrows(ALLBlueException.class, () -> ALLBlue.open(target));
        OpenRetry retry = new OpenRetry(25, Duration.ofMillis(30), Duration.ofSeconds(3));
        CompletableFuture<ALLBlueChannel> pending = ALLBlue.openAsync(target, false, retry);
        try (ServerSocket server = new ServerSocket()) {
            Thread.sleep(100);
            server.bind(new InetSocketAddress("127.0.0.1", port));
            server.setSoTimeout(3000);
            try (ALLBlueChannel channel = pending.get(4, TimeUnit.SECONDS); Socket peer = server.accept()) {
                channel.write(new byte[]{37});
                assertEquals(37, peer.getInputStream().read());
                peer.getOutputStream().write(71);
                assertArrayEquals(new byte[]{71}, channel.readExact(1, Duration.ofSeconds(2)));
            }
        } finally { pending.cancel(false); }
    }

    @Test void totalDeadlineAndCallerCancellationDuringLongWait() throws Exception {
        TcpEndpoint target = endpoint(unusedPort());
        OpenRetry retry = new OpenRetry(3, Duration.ofSeconds(3), Duration.ofMillis(100));
        assertThrows(ALLBlueException.Timeout.class, () -> ALLBlue.open(target, retry));
        CompletableFuture<ALLBlueChannel> pending = ALLBlue.openAsync(target,
                new OpenRetry(3, Duration.ofSeconds(3), Duration.ofSeconds(9)));
        Thread.sleep(50);
        assertTrue(pending.cancel(false));
        assertThrows(CancellationException.class, pending::join);
    }

    @Test void rejectsInvalidCountsAndDurations() {
        assertThrows(ALLBlueException.InvalidArgument.class, () -> new OpenRetry(0, Duration.ZERO, Duration.ofSeconds(2)));
        assertThrows(ALLBlueException.InvalidArgument.class, () -> new OpenRetry(2, Duration.ofMillis(-1), Duration.ofSeconds(2)));
        assertThrows(ALLBlueException.InvalidArgument.class, () -> new OpenRetry(2, Duration.ZERO, Duration.ZERO));
    }
}
