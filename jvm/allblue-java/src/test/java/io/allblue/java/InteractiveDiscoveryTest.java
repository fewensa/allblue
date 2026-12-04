package io.allblue.java;

import io.allblue.core.Transport;
import io.allblue.core.WatchSubscription;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

class InteractiveDiscoveryTest {
    @Test void nativeSerialActivityEndsWhenInteractiveSubscriberCloses() throws Exception {
        assumeTrue(System.getProperty("os.name").equals("Linux"));
        LinkedBlockingQueue<Boolean> activity = new LinkedBlockingQueue<>();
        AtomicReference<Throwable> failure = new AtomicReference<>();
        try (WatchSubscription observer = ALLBlue.watchDiscoveryState(Transport.SERIAL, activity::add)) {
            assertEquals(Boolean.FALSE, activity.poll(3, TimeUnit.SECONDS));
            try (WatchSubscription scan = ALLBlue.discover(Transport.SERIAL, true, null,
                    device -> {}, () -> {}, failure::set)) {
                assertEquals(Boolean.TRUE, activity.poll(3, TimeUnit.SECONDS));
            }
            assertEquals(Boolean.FALSE, activity.poll(3, TimeUnit.SECONDS));
            assertNull(failure.get());
        }
    }

    @Test void cancellingStartupNeverLeavesAnActiveLease() {
        assumeTrue(System.getProperty("os.name").equals("Linux"));
        AtomicReference<Throwable> failure = new AtomicReference<>();
        ALLBlue.discover(Transport.SERIAL, true, null, device -> {}, () -> {}, failure::set).close();
        assertNull(failure.get());
        assertFalse(ALLBlue.isDiscovering(Transport.SERIAL));
    }
}
