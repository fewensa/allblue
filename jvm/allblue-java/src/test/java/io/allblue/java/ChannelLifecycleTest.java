package io.allblue.java;

import io.allblue.core.*;
import java.io.*;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;
import org.junit.jupiter.api.*;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(20)
class ChannelLifecycleTest {
    private static final Duration WAIT = Duration.ofSeconds(2);

    @Test void localCloseRetainsReasonThroughCallbackAndCleanup() throws Exception {
        NativeChannel ch = NativeChannel.loopback();
        BlockingQueue<DisconnectReason> reasons = new LinkedBlockingQueue<>();
        try (WatchSubscription watch = ch.watchState(state -> {
            if (state == ConnectionState.DISCONNECTED) reasons.add(ch.disconnectReason());
        })) {
            assertNull(ch.disconnectReason());
            ch.close();
            ch.close();
            assertEquals(DisconnectReason.Kind.LOCAL_CLOSE, reasons.remove().kind());
            assertTrue(reasons.isEmpty());
            assertEquals(ConnectionState.DISCONNECTED, ch.state());
            assertEquals(DisconnectReason.Kind.LOCAL_CLOSE, ch.disconnectReason().kind());
            assertNull(ch.disconnectReason().diagnostic());
        } finally { ch.close(); }
    }

    @Test void watchPacketsPreservesBoundaries() throws Exception {
        BlockingQueue<ALLBluePacket> packets = new LinkedBlockingQueue<>();
        try (NativeChannel ch = NativeChannel.loopback(); WatchSubscription watch = ch.watchPackets(packets::add)) {
            byte[] first = {1, 2}, second = {3, 4, 5};
            ch.write(first);
            ch.write(second);
            for (byte[] expected : Arrays.asList(first, second)) {
                ALLBluePacket packet = packets.poll(2, TimeUnit.SECONDS);
                assertNotNull(packet);
                assertArrayEquals(expected, packet.data());
                assertNull(packet.serviceUuid());
                assertNull(packet.characteristicUuid());
            }
        }
    }

    @Test void twoWatchersObserveClearedAndReadData() throws Exception {
        BlockingQueue<byte[]> a = new LinkedBlockingQueue<>(), b = new LinkedBlockingQueue<>();
        try (NativeChannel ch = NativeChannel.loopback();
             WatchSubscription first = ch.watch(a::add); WatchSubscription second = ch.watch(b::add);
             WatchSubscription states = ch.watchState(s -> {})) {
            assertEquals(ConnectionState.CONNECTED, ch.state());
            assertEquals(64, ch.maxPacketSize());
            byte[] old = {7};
            ch.write(old);
            ch.clearReadBuffer();
            assertEquals(0, ch.tryRead(1).length);
            byte[] frame = new byte[128];
            new Random(12).nextBytes(frame);
            ch.write(frame, WriteMode.CHUNKED);
            assertArrayEquals(frame, ch.readExact(128, WAIT));
            for (BlockingQueue<byte[]> queue : java.util.Arrays.asList(a, b)) {
                assertArrayEquals(old, queue.poll(2, TimeUnit.SECONDS));
                assertArrayEquals(Arrays.copyOfRange(frame, 0, 64), queue.poll(2, TimeUnit.SECONDS));
                assertArrayEquals(Arrays.copyOfRange(frame, 64, 128), queue.poll(2, TimeUnit.SECONDS));
            }
        }
    }

    @Test void creditProtocolsAndParserChurnSurviveGc() {
        assertEquals(1000, WriteMode.CUSTOM_FLOW.code());
        assertEquals(1000, BleProfile.CUSTOM.code());
        try (NativeChannel ch = NativeChannel.loopback()) {
            ch.pushFlow(new byte[]{2, 3, 0});
            ch.pushFlow(new byte[]{1, 2});
            ch.write(new byte[5], WriteMode.IVT_FF03);
            assertEquals(5, ch.readExact(5, WAIT).length);
            AtomicInteger calls = new AtomicInteger();
            byte[] signal = {1};
            for (int round = 0; round < 50; round++) {
                ch.setCustomFlow(new CustomFlowConfig(1, 8, bytes -> {
                    calls.incrementAndGet();
                    return new FlowDecision(bytes[0], 8);
                }));
                System.gc();
                for (int i = 0; i < 1000; i++) ch.pushFlow(signal);
                ch.write(new byte[16], WriteMode.CUSTOM_FLOW);
                assertEquals(16, ch.readExact(16, WAIT).length);
                ch.setCustomFlow(null);
                ch.pushFlow(signal);
            }
            assertEquals(50_000, calls.get());
            assertThrows(ALLBlueException.Unsupported.class, () -> ch.write(signal, WriteMode.CUSTOM_FLOW));
            ch.setCustomFlow(new CustomFlowConfig(1, 8, ignored -> { throw new IllegalStateException(); }));
            ch.pushFlow(signal);
            assertEquals(ConnectionState.CONNECTED, ch.state());
        }
    }

    @Test void replacingParserWaitsForActiveInvocation() throws Exception {
        CountDownLatch entered = new CountDownLatch(1), resume = new CountDownLatch(1);
        try (NativeChannel ch = NativeChannel.loopback()) {
            ch.setCustomFlow(new CustomFlowConfig(1, 8, bytes -> {
                entered.countDown();
                try { resume.await(); }
                catch (InterruptedException e) { Thread.currentThread().interrupt(); }
                return FlowDecision.NO_CHANGE;
            }));
            CompletableFuture<Void> push = CompletableFuture.runAsync(() -> ch.pushFlow(new byte[]{1}));
            assertTrue(entered.await(2, TimeUnit.SECONDS));
            CountDownLatch replacing = new CountDownLatch(1);
            AtomicInteger newCalls = new AtomicInteger();
            CompletableFuture<Void> replace = CompletableFuture.runAsync(() -> {
                replacing.countDown();
                ch.setCustomFlow(new CustomFlowConfig(1, 8, bytes -> {
                    newCalls.incrementAndGet();
                    return FlowDecision.NO_CHANGE;
                }));
            });
            try {
                assertTrue(replacing.await(2, TimeUnit.SECONDS));
                System.gc();
                assertThrows(TimeoutException.class, () -> replace.get(50, TimeUnit.MILLISECONDS));
            } finally { resume.countDown(); }
            push.get(2, TimeUnit.SECONDS);
            replace.get(2, TimeUnit.SECONDS);
            ch.pushFlow(new byte[]{2});
            assertEquals(1, newCalls.get());
        }
    }

    @Test void cancellingListenerAndClosingBlockedReaders() throws Exception {
        try (NativeChannel ch = NativeChannel.loopback()) {
            AtomicReference<WatchSubscription> watch = new AtomicReference<>();
            CountDownLatch cancelled = new CountDownLatch(1);
            watch.set(ch.watch(bytes -> { watch.get().cancel(); cancelled.countDown(); }));
            ch.write(new byte[]{1});
            assertTrue(cancelled.await(2, TimeUnit.SECONDS));
            ch.clearReadBuffer();
            CompletableFuture<byte[]> pending = ch.readExactAsync(1, Duration.ofSeconds(30));
            ch.close();
            ExecutionException failure = assertThrows(ExecutionException.class, () -> pending.get(2, TimeUnit.SECONDS));
            assertTrue(failure.getCause() instanceof IllegalStateException ||
                    failure.getCause() instanceof ALLBlueException.Disconnected);
            assertThrows(IllegalStateException.class, () -> ch.tryRead(1));
        }
    }

    @Test void closingDeliversTerminalStateAndStaleSubscriptionsAreHarmless() throws Exception {
        BlockingQueue<ConnectionState> states = new LinkedBlockingQueue<>();
        CountDownLatch observed = new CountDownLatch(1);
        NativeChannel ch = NativeChannel.loopback();
        try (WatchSubscription state = ch.watchState(states::add)) {
            WatchSubscription previous = ch.watch(bytes -> {});
            previous.cancel();
            try (WatchSubscription current = ch.watch(bytes -> observed.countDown())) {
                previous.cancel();
                ch.write(new byte[]{1});
                assertTrue(observed.await(2, TimeUnit.SECONDS));
                ch.close();
                assertEquals(ConnectionState.DISCONNECTED, states.poll());
            }
        } finally { ch.close(); }
    }

    @Test void streamViewsRespectSlicesAndUnsignedBytes() throws Exception {
        try (NativeChannel ch = NativeChannel.loopback(); OutputStream out = ch.asOutputStream(WriteMode.DEFAULT);
             InputStream in = ch.asInputStream(WAIT)) {
            out.write(255);
            out.write(new byte[]{1, 2, 3}, 1, 2);
            assertEquals(255, in.read());
            byte[] dst = new byte[4];
            assertEquals(2, in.read(dst, 1, 2));
            assertArrayEquals(new byte[]{0, 2, 3, 0}, dst);
            assertEquals(0, in.read(dst, 4, 0));
        }
    }
}
