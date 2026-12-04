package io.allblue.hid;

import java.time.Duration;
import java.util.concurrent.CancellationException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class HidOpenRetryTest {
    @Test void boundedOptionsValidateBeforeOpeningAHidDevice() {
        Duration limit = Duration.ofMillis(0xffff_ffffL);
        HidOpenRetry valid = new HidOpenRetry(0xffff_ffffL, Duration.ZERO, limit);
        assertEquals(0xffff_ffffL, valid.maxAttempts());
        assertEquals(Duration.ZERO, valid.delay());
        assertEquals(limit, valid.timeout());
        assertEquals(-1, assertThrows(HidException.class,
                () -> new HidOpenRetry(0, Duration.ZERO, limit)).code());
        assertThrows(HidException.class, () -> new HidOpenRetry(2, Duration.ofNanos(-1), limit));
        assertThrows(HidException.class, () -> new HidOpenRetry(2, Duration.ZERO, Duration.ZERO));
        assertThrows(HidException.class, () -> new HidOpenRetry(2, limit.plusNanos(1), limit));
    }

    @Test void pendingCancellationReleasesInputsBeforeExecutorAdmission() {
        AtomicReference<Runnable> pending = new AtomicReference<>();
        AtomicBoolean released = new AtomicBoolean();
        HidOpenRetry retry = new HidOpenRetry(2, Duration.ZERO, Duration.ofSeconds(1));
        java.util.concurrent.CompletableFuture<ALLBlueHidDevice> future = HidOpenOperation.submit(retry, pending::set,
                control -> { throw new AssertionError("Cancelled open reached native acquisition"); },
                () -> assertTrue(released.compareAndSet(false, true)));
        assertTrue(future.cancel(false));
        assertTrue(released.get());
        pending.get().run();
        assertThrows(CancellationException.class, future::join);
    }

    @Test void controlledOpenRejectsAnEmptySelectionWithoutHardware() {
        HidOpenRetry retry = new HidOpenRetry(2, Duration.ZERO, Duration.ofSeconds(1));
        assertEquals(-2, assertThrows(HidException.class, () -> ALLBlueHidDevice.open("", retry)).code());
    }

}
