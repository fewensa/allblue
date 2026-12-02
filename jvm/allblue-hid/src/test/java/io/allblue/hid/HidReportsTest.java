package io.allblue.hid;

import java.time.Duration;
import java.util.concurrent.*;
import org.junit.jupiter.api.*;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(10)
class HidReportsTest {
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
