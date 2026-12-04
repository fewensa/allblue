package io.allblue.hid;

import java.time.Duration;
import java.util.concurrent.*;
import org.junit.jupiter.api.*;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(10)
class HidReportsTest {
    @Test void outputTicketsExcludeIdAndCancellationLeavesFeaturesAndFutureReportsAlone() throws Exception {
        BlockingQueue<Runnable> tasks = new LinkedBlockingQueue<>();
        byte id = (byte)255;
        byte[] data = {7, 0, 9};
        try (ALLBlueHidDevice dev = ALLBlueHidDevice.loopback()) {
            CompletableFuture<HidWriteReport> queued = dev.writeReportAsync(id, data,
                    () -> fail("Opaque custom output has no submission milestone"), tasks::add);
            CompletableFuture<Integer> ordinary = dev.writeOutputReportAsync(id, data, tasks::add);
            dev.cancelWrites();
            dev.sendFeatureReport(id, new byte[]{8});
            CompletableFuture<HidWriteReport> later = dev.writeReportAsync(id, data, null, tasks::add);
            for (int i = 0; i < 3; i++) tasks.remove().run();
            HidWriteReport cancelled = queued.get();
            assertEquals(HidWriteReport.Outcome.CANCELLED, cancelled.outcome());
            assertEquals(-11, cancelled.error().code());
            assertEquals(0, cancelled.confirmedBytes());
            assertEquals(3, cancelled.unsubmittedBytes());
            assertEquals(-11, ((HidException)assertThrows(ExecutionException.class, ordinary::get).getCause()).code());
            HidWriteReport success = later.get();
            assertEquals(HidWriteReport.Outcome.SUCCESS, success.outcome());
            assertEquals(HidWriteReport.Confirmation.DRIVER_ACCEPTED, success.confirmation());
            assertFalse(success.observesSubmission());
            assertEquals(3, success.confirmedBytes());
            assertEquals(Long.valueOf(0), success.submittedUnknownBytes());
            HidInputReport received = dev.readInputReport(3, Duration.ofSeconds(1));
            assertEquals(255, received.reportId());
            assertArrayEquals(data, received.data());
            assertArrayEquals(new byte[]{8}, dev.getFeatureReport(id, 1));
            assertEquals(0, dev.writeReport((byte)0, new byte[0], null).confirmedBytes());
            dev.close();
            assertEquals(-5, dev.writeReport(id, data, null).error().code());
        }
    }

    @Test void idsAndPayloadsRemainIndependentAcrossReadWatchAndFeatureReports() throws Exception {
        BlockingQueue<HidInputReport> reports = new LinkedBlockingQueue<>();
        try (ALLBlueHidDevice dev = ALLBlueHidDevice.loopback(); HidSubscription sub = dev.watchInputReports(reports::add)) {
            for (byte id : new byte[]{0, 2, (byte)255}) {
                byte[] data = {0, id, 42};
                assertEquals(3, dev.writeOutputReport(id, data));
                HidException shortBuffer = assertThrows(HidException.class, () -> dev.readInputReport(2, Duration.ZERO));
                assertEquals(-6, shortBuffer.code());
                HidInputReport input = dev.readInputReport(3, Duration.ofSeconds(1));
                assertEquals(Byte.toUnsignedInt(id), input.reportId());
                assertArrayEquals(data, input.data());
                HidInputReport watched = reports.poll(2, TimeUnit.SECONDS);
                assertNotNull(watched);
                assertEquals(input.reportId(), watched.reportId());
                assertArrayEquals(data, watched.data());
                dev.sendFeatureReport(id, data);
            }
            for (byte id : new byte[]{0, 2, (byte)255})
                assertArrayEquals(new byte[]{0, id, 42}, dev.getFeatureReport(id, 3));
            assertEquals(0, dev.writeOutputReport((byte)2, new byte[0]));
            assertEquals(2, dev.readInputReport(0, Duration.ZERO).reportId());
        }
    }
    @Test void clearDiscardsQueuedInput() {
        try (ALLBlueHidDevice dev = ALLBlueHidDevice.loopback()) {
            dev.writeOutputReport((byte)1, new byte[]{1});
            dev.clearReadBuffer();
            dev.writeOutputReport((byte)2, new byte[]{2});
            assertEquals(2, dev.readInputReport(1, Duration.ZERO).reportId());
        }
    }
    @Test void snapshotsDiscoveryAndRepeatedClose() {
        assertTrue(ALLBlueHidDevice.devices(info -> false).isEmpty());
        try (HidSubscription sub = ALLBlueHidDevice.discover(info -> false, info -> fail())) { sub.cancel(); }
        ALLBlueHidDevice dev = ALLBlueHidDevice.loopback();
        dev.close();
        dev.close();
        assertThrows(IllegalStateException.class, () -> dev.getFeatureReport((byte)0, 4));
    }
}
