package io.allblue.hid;

import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(10)
class HidDiscoveryStateTest {
    @Test void observersShareTheNativeMonitorAndReleaseTheLastLease() throws Exception {
        BlockingQueue<Boolean> states = new LinkedBlockingQueue<>();
        BlockingQueue<Boolean> late = new LinkedBlockingQueue<>();
        try (HidSubscription observer = ALLBlueHidDevice.watchDiscoveryState(states::add)) {
            assertEquals(false, states.poll(2, TimeUnit.SECONDS));
            ALLBlueHidDevice.devices(info -> false);
            assertFalse(ALLBlueHidDevice.isDiscovering());
            try (HidSubscription first = ALLBlueHidDevice.discover(info -> {});
                 HidSubscription second = ALLBlueHidDevice.discover(info -> false, info -> {});
                 HidSubscription other = ALLBlueHidDevice.watchDiscoveryState(late::add)) {
                assertEquals(true, states.poll(2, TimeUnit.SECONDS));
                assertEquals(true, late.poll(2, TimeUnit.SECONDS));
                first.close();
                second.checkStatus();
                assertTrue(ALLBlueHidDevice.isDiscovering());
                second.close();
                assertEquals(false, late.poll(2, TimeUnit.SECONDS));
                assertEquals(false, states.poll(2, TimeUnit.SECONDS));
            }
            assertFalse(ALLBlueHidDevice.isDiscovering());
        }
    }
}
