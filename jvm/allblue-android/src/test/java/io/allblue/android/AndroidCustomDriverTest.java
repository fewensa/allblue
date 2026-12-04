package io.allblue.android;

import io.allblue.core.*;
import io.allblue.core.endpoint.CustomEndpoint;
import java.time.Duration;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.annotation.Config;
import static org.junit.Assert.*;

/** Hosted Android facade with caller-managed I/O and no platform permission or physical radio. */
@RunWith(AllBlueRobolectricRunner.class)
@Config(sdk = 34)
public class AndroidCustomDriverTest {
    @Test public void callerManagedBleConnectionSkipsPlatformAcquisition() {
        ALLBlueAndroid.resetForTesting();
        CustomDriver driver = new CustomDriver() {
            private Sink sink;
            @Override public Transport transport() { return Transport.BLE; }
            @Override public void attach(Sink value) { sink = value; }
            @Override public int maxPacketSize() { return 20; }
            @Override public int writePacket(byte[] packet, Write write) { sink.receive(packet); return packet.length; }
            @Override public void detach(Sink value) { assertSame(sink, value); sink = null; }
            @Override public void close() { fail("Borrowed driver closed"); }
        };
        try (ALLBlueChannel ch = ALLBlueAndroid.open(new CustomEndpoint(driver))) {
            ch.write(new byte[]{1, 2});
            assertArrayEquals(new byte[]{1, 2}, ch.readExact(2, Duration.ofSeconds(2)));
        }
    }
}
