package io.allblue.android;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

final class ProcessNetworkOwnerTest {
    private static final class Host implements ProcessNetworkOwner.Host<String> {
        String current = "mobile";
        final List<String> writes = new ArrayList<>();
        Runnable lost;
        int stops;
        boolean allow = true, available = true;
        public String current() { return current; }
        public boolean available(String target) { return available; }
        public boolean bind(String target) {
            if (!allow) return false;
            writes.add(target);
            current = target;
            return true;
        }
        public Runnable watchLoss(String target, Runnable callback) {
            lost = callback;
            return () -> stops++;
        }
    }

    @Test void concurrentLeasesRejectConflictAndRestoreOnce() throws Exception {
        Host host = new Host();
        ProcessNetworkOwner<String> owner = new ProcessNetworkOwner<>(host);
        ExecutorService pool = Executors.newFixedThreadPool(2);
        try {
            List<Future<Integer>> joined = pool.invokeAll(List.of(() -> owner.acquire("wifi"), () -> owner.acquire("wifi")));
            int a = joined.get(0).get(), b = joined.get(1).get();
            assertTrue(a > 0 && b > 0 && a != b);
            assertEquals(-8, owner.acquire("other"));
            owner.release(a);
            owner.release(a);
            assertEquals("wifi", host.current);
            assertEquals(0, host.stops);
            owner.release(b);
            assertEquals(List.of("wifi", "mobile"), host.writes);
            assertEquals(1, host.stops);
        } finally { pool.shutdownNow(); }
    }

    @Test void observedLossAndStaleCallbacksDoNotReleaseReplacement() {
        Host host = new Host();
        ProcessNetworkOwner<String> owner = new ProcessNetworkOwner<>(host);
        int old = owner.acquire("wifi");
        Runnable stale = host.lost;
        stale.run();
        assertEquals("mobile", host.current);
        int current = owner.acquire("wifi");
        stale.run();
        owner.release(old);
        assertEquals("wifi", host.current);
        owner.release(current);
        assertEquals("mobile", host.current);
    }

    @Test void preserveAlreadyBoundOrExternallyChangedDefault() {
        Host host = new Host();
        ProcessNetworkOwner<String> owner = new ProcessNetworkOwner<>(host);
        owner.release(owner.acquire("mobile"));
        assertTrue(host.writes.isEmpty());
        int old = owner.acquire("wifi");
        host.current = "vpn";
        owner.release(old);
        assertEquals("vpn", host.current);
        assertEquals(List.of("wifi"), host.writes);
    }

    @Test void failedRestoreCanBeRetried() {
        Host host = new Host();
        ProcessNetworkOwner<String> owner = new ProcessNetworkOwner<>(host);
        int lease = owner.acquire("wifi");
        host.allow = false;
        assertEquals(-9, owner.release(lease));
        assertEquals(0, host.stops);
        host.allow = true;
        assertEquals(0, owner.release(lease));
        assertEquals("mobile", host.current);
        assertEquals(1, host.stops);
    }

    @Test void failedFinalizerRestoreAndFailedLossRestoreDoNotLeavePhantomOwners() {
        for (boolean loss : new boolean[]{true, false}) {
            Host host = new Host();
            ProcessNetworkOwner<String> owner = new ProcessNetworkOwner<>(host);
            int old = owner.acquire("wifi");
            host.allow = false;
            if (loss) host.lost.run(); else owner.abandon(old);
            assertEquals(-9, owner.acquire("wifi"));
            host.allow = true;
            int next = owner.acquire("wifi");
            assertTrue(next > 0 && next != old);
            owner.release(old);
            assertEquals("wifi", host.current);
            owner.release(next);
            assertEquals("mobile", host.current);
            assertEquals(List.of("wifi", "mobile", "wifi", "mobile"), host.writes);
        }
    }

    @Test void failedAcquisitionReleasesCallbackAndAllowsRetry() {
        Host host = new Host();
        ProcessNetworkOwner<String> owner = new ProcessNetworkOwner<>(host);
        host.allow = false;
        assertEquals(-9, owner.acquire("wifi"));
        assertEquals(1, host.stops);
        host.available = false;
        assertEquals(-5, owner.acquire("wifi"));
        assertEquals(2, host.stops);
        host.allow = host.available = true;
        host.current = null;
        owner.release(owner.acquire("wifi"));
        assertNull(host.current);
    }
}
