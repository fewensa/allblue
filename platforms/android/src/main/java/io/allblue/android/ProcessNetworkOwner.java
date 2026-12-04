package io.allblue.android;

import java.util.HashSet;
import java.util.Objects;
import java.util.Set;

/** All entry points share this owner. An old callback cannot retire a replacement generation. */
final class ProcessNetworkOwner<N> {
    interface Host<N> {
        N current();
        boolean available(N target);
        boolean bind(N target);
        Runnable watchLoss(N target, Runnable lost);
    }

    private final class Active {
        final N target, previous;
        final Set<Integer> leases = new HashSet<>();
        Runnable stop;
        boolean lost;
        Active(N target, N previous) { this.target = target; this.previous = previous; }
    }

    private final Host<N> host;
    private Active active;
    private int next;
    ProcessNetworkOwner(Host<N> host) { this.host = host; }

    private int lease(Active entry) {
        // Positive IDs are leases; negative values are ABI errors.
        do { next = next == Integer.MAX_VALUE ? 1 : next + 1; } while (!entry.leases.add(next));
        return next;
    }

    synchronized int acquire(N target) {
        if (target == null) return -1;
        N previous = host.current();
        if (active != null && !Objects.equals(previous, active.target)) retire(active, false);
        if (active != null && (active.lost || active.leases.isEmpty())) {
            int restored = retire(active, true);
            if (restored < 0) return restored;
            previous = host.current();
        }
        if (active != null) {
            if (!active.target.equals(target)) return -8;
            if (host.available(target)) return lease(active);
            retire(active, true);
            return -5;
        }

        Active entry = new Active(target, previous);
        entry.stop = host.watchLoss(target, () -> lost(entry));
        try {
            if (entry.lost || !host.available(target)) return -5;
            if (!target.equals(previous) && !host.bind(target)) return -9;
            active = entry;
            return lease(entry);
        } finally {
            if (active != entry) entry.stop.run();
        }
    }

    private synchronized void lost(Active entry) {
        entry.lost = true;
        if (active == entry) retire(entry, true);
    }

    synchronized int release(int id) {
        if (active == null || !active.leases.contains(id)) return 0;
        if (active.leases.size() == 1) return retire(active, true);
        active.leases.remove(id);
        return 0;
    }

    synchronized void abandon(int id) {
        if (active == null || !active.leases.remove(id)) return;
        // A finalizer cannot retry. Keep an empty generation if restoration fails
        // so the loss callback or the next acquisition can finish restoring it.
        if (active.leases.isEmpty()) retire(active, true);
    }

    private int retire(Active entry, boolean restore) {
        if (restore && !entry.target.equals(entry.previous) && entry.target.equals(host.current())) {
            // Keep the lease on a failed restore so its owner can retry release.
            N prior = entry.previous;
            if (prior != null && !host.available(prior)) prior = null;
            if (!host.bind(prior)) return -9;
        }
        active = null;
        entry.leases.clear();
        entry.stop.run();
        return 0;
    }
}
