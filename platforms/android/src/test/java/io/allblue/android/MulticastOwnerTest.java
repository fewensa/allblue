package io.allblue.android;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

final class MulticastOwnerTest {
    @Test void overlappingUsersAndFailedJoinReleaseOnlyTheirOwnReference() throws Exception {
        AtomicInteger locks = new AtomicInteger(), unlocks = new AtomicInteger();
        MulticastOwner owner = new MulticastOwner(() -> {
            locks.incrementAndGet();
            return unlocks::incrementAndGet;
        });
        owner.acquire();
        owner.acquire();
        owner.acquire(); // Third caller fails to join its group.
        owner.release();
        assertEquals(1, locks.get());
        assertEquals(0, unlocks.get());
        CountDownLatch start = new CountDownLatch(1);
        Thread other = new Thread(() -> {
            try { start.await(); } catch (InterruptedException error) { throw new AssertionError(error); }
            owner.release();
        });
        other.start();
        start.countDown();
        owner.release();
        other.join();
        assertEquals(1, unlocks.get());
        owner.acquire();
        owner.release();
        assertEquals(2, locks.get());
        assertEquals(2, unlocks.get());
    }

    @Test void deniedLockDoesNotLeavePhantomOwner() {
        AtomicInteger calls = new AtomicInteger(), releases = new AtomicInteger();
        MulticastOwner owner = new MulticastOwner(() -> {
            if (calls.getAndIncrement() == 0) throw new SecurityException();
            return releases::incrementAndGet;
        });
        assertThrows(SecurityException.class, owner::acquire);
        owner.acquire();
        owner.release();
        assertEquals(1, releases.get());
    }
}
