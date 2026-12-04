package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.UdpEndpoint;
import java.net.*;
import java.time.Duration;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.*;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(10)
class WriteReportTest {
    @Test void oneCutoffIncludesTheActiveWriteAndBothSchedulerQueues() throws Exception {
        try (NativeChannel ch = NativeChannel.loopback()) {
            BlockingQueue<Runnable> scheduler = new LinkedBlockingQueue<>();
            AtomicInteger calls = new AtomicInteger();
            ch.pushFlow(new byte[]{2, 1, 0});
            ch.pushFlow(new byte[]{1, 1});
            CompletableFuture<WriteReport> active = ch.writeReportAsync(new byte[]{1, 2}, WriteMode.IVT_FF03,
                    calls::incrementAndGet, ForkJoinPool.commonPool());
            assertArrayEquals(new byte[]{1}, ch.readExact(1, Duration.ofSeconds(2)));
            CompletableFuture<WriteReport> queued = ch.writeReportAsync(new byte[]{3}, WriteMode.DEFAULT,
                    calls::incrementAndGet, scheduler::add);
            java.nio.ByteBuffer direct = java.nio.ByteBuffer.allocateDirect(1);
            direct.put((byte)4).flip();
            CompletableFuture<Void> queuedBuffer = ch.writeAsync(direct, WriteMode.DEFAULT, scheduler::add);
            ch.cancelWrites();
            CompletableFuture<WriteReport> later = ch.writeReportAsync(new byte[]{5}, WriteMode.DEFAULT, null, scheduler::add);
            for (int i = 0; i < 3; i++) scheduler.remove().run();
            assertEquals(1, active.get(2, TimeUnit.SECONDS).confirmedBytes());
            assertEquals(WriteReport.Outcome.CANCELLED, active.get().outcome());
            assertEquals(WriteReport.Outcome.CANCELLED, queued.get().outcome());
            assertEquals(1, queued.get().unsubmittedBytes());
            assertTrue(assertThrows(ExecutionException.class, queuedBuffer::get).getCause() instanceof ALLBlueException.Cancelled);
            assertEquals(0, direct.position());
            assertEquals(0, calls.get());
            assertEquals(WriteReport.Outcome.SUCCESS, later.get().outcome());
            assertArrayEquals(new byte[]{5}, ch.readExact(1, Duration.ofSeconds(2)));
            assertEquals(0, ch.tryRead(16).length);
        }
    }

    @Test void cancelledIvtWritePreservesPrefixAndLaterWriteIsIndependent() throws Exception {
        try (NativeChannel ch = NativeChannel.loopback()) {
            AtomicInteger calls = new AtomicInteger();
            ch.pushFlow(new byte[]{2, 2, 0});
            ch.pushFlow(new byte[]{1, 1});
            CompletableFuture<WriteReport> pending = CompletableFuture.supplyAsync(() ->
                    ch.writeReport(new byte[]{1, 2, 3, 4}, WriteMode.IVT_FF03, calls::incrementAndGet));
            assertArrayEquals(new byte[]{1, 2}, ch.readExact(2, Duration.ofSeconds(2)));
            ch.cancelWrites();
            WriteReport result = pending.get(2, TimeUnit.SECONDS);
            assertEquals(WriteReport.Outcome.CANCELLED, result.outcome());
            assertTrue(result.error() instanceof ALLBlueException.Cancelled);
            assertEquals(2, result.confirmedBytes());
            assertEquals(2, result.unsubmittedBytes());
            assertFalse(result.observesSubmission());
            assertEquals(0, calls.get());
            assertEquals(WriteReport.Outcome.SUCCESS, ch.writeReport(new byte[]{5}, null).outcome());
            assertArrayEquals(new byte[]{5}, ch.readExact(1, Duration.ofSeconds(2)));
            ch.close();
            WriteReport closed = ch.writeReport(new byte[]{1, 2}, null);
            assertEquals(WriteReport.Outcome.FAILURE, closed.outcome());
            assertEquals(2, closed.unsubmittedBytes());
            assertTrue(closed.error() instanceof ALLBlueException.Disconnected);
        }
    }

    @Test void udpReportsOneOsSubmissionAndKeepsDatagramWhole() throws Exception {
        try (DatagramSocket server = new DatagramSocket(0, InetAddress.getLoopbackAddress());
             ALLBlueChannel channel = ALLBlue.open(UdpEndpoint.builder(server.getLocalAddress().getHostAddress(),
                     server.getLocalPort()).build())) {
            AtomicInteger calls = new AtomicInteger();
            byte[] data = {7, 0, 9};
            WriteReport result = channel.writeReport(data, calls::incrementAndGet);
            assertEquals(1, calls.get());
            assertTrue(result.observesSubmission());
            assertEquals(WriteReport.Outcome.SUCCESS, result.outcome());
            assertEquals(WriteReport.Confirmation.OS_ACCEPTED, result.confirmation());
            assertEquals(data.length, result.confirmedBytes());
            assertEquals(Long.valueOf(0), result.submittedUnknownBytes());
            assertEquals(0, result.unsubmittedBytes());
            assertNull(result.error());
            server.setSoTimeout(2000);
            DatagramPacket packet = new DatagramPacket(new byte[data.length + 1], data.length + 1);
            server.receive(packet);
            assertEquals(data.length, packet.getLength());
            assertArrayEquals(data, java.util.Arrays.copyOf(packet.getData(), packet.getLength()));
        }
    }
}
