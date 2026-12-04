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

    @Test void transferredAttachFailureIsTerminal() {
        CustomDriverTest.Echo driver = new CustomDriverTest.Echo() {
            @Override public void attach(Sink sink) {
                super.attach(sink);
                throw new ALLBlueException.Permission("denied");
            }
        };
        CustomEndpoint target = new CustomEndpoint(driver, CustomEndpoint.Ownership.TRANSFERRED);
        assertThrows(ALLBlueException.Permission.class, () -> ALLBlue.open(target,
                new OpenRetry(4, Duration.ZERO, Duration.ofSeconds(2))));
        assertEquals(1, driver.detaches);
        assertEquals(1, driver.closes);
    }

    @Test void expiredConcreteDriverAttachClosesTheLateChannel() throws Exception {
        CountDownLatch attached = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1);
        CountDownLatch closed = new CountDownLatch(1);
        CustomDriverTest.Echo driver = new CustomDriverTest.Echo() {
            @Override public void attach(Sink sink) {
                super.attach(sink);
                attached.countDown();
                try { assertTrue(release.await(4, TimeUnit.SECONDS)); }
                catch (InterruptedException error) { throw new AssertionError(error); }
            }
            @Override public void close() { super.close(); closed.countDown(); }
        };
        CustomEndpoint target = new CustomEndpoint(driver, CustomEndpoint.Ownership.TRANSFERRED);
        CompletableFuture<ALLBlueChannel> result = ALLBlue.openAsync(target,
                new OpenRetry(3, Duration.ZERO, Duration.ofMillis(500)));
        try {
            assertTrue(attached.await(2, TimeUnit.SECONDS));
            ExecutionException failure = assertThrows(ExecutionException.class, () -> result.get(2, TimeUnit.SECONDS));
            assertInstanceOf(ALLBlueException.Timeout.class, failure.getCause());
        } finally { release.countDown(); }
        assertTrue(closed.await(2, TimeUnit.SECONDS));
        assertEquals(1, driver.closes);
        assertEquals(1, driver.detaches);
    }

    @Test void rejectsInvalidCountsAndDurations() {
        assertThrows(ALLBlueException.InvalidArgument.class, () -> new OpenRetry(0, Duration.ZERO, Duration.ofSeconds(2)));
        assertThrows(ALLBlueException.InvalidArgument.class, () -> new OpenRetry(2, Duration.ofMillis(-1), Duration.ofSeconds(2)));
        assertThrows(ALLBlueException.InvalidArgument.class, () -> new OpenRetry(2, Duration.ZERO, Duration.ZERO));
    }
}
