package io.allblue.android;

/** Shares one OS lock across channels and discovery sessions. */
final class MulticastOwner {
    interface Acquire { Runnable acquire(); }

    private final Acquire create;
    private Runnable unlock;
    private int users;

    MulticastOwner(Acquire create) { this.create = create; }

    synchronized void acquire() {
        if (users == 0) unlock = create.acquire();
        users++;
    }

    synchronized void release() {
        if (users == 0 || --users != 0) return;
        try { unlock.run(); }
        finally { unlock = null; }
    }
}
