package io.allblue.jni;

import java.lang.ref.PhantomReference;
import java.lang.ref.ReferenceQueue;
import java.util.Collections;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/** Java 8 fallback cleanup for an owner that did not explicitly close its handle. */
final class ResourceCleanup extends PhantomReference<NativeResource> {
    private static final ReferenceQueue<NativeResource> QUEUE = new ReferenceQueue<>();
    private static final Set<ResourceCleanup> LIVE = Collections.newSetFromMap(new ConcurrentHashMap<>());
    private final Runnable cleanup;

    static {
        Thread worker = new Thread(() -> {
            for (;;) {
                try { ((ResourceCleanup) QUEUE.remove()).clean(); }
                catch (InterruptedException ignored) { /* Continue waiting for abandoned resources. */ }
                catch (Throwable ignored) { /* One failed release must not stop subsequent releases. */ }
            }
        }, "allblue-resource-cleanup");
        worker.setDaemon(true);
        worker.start();
    }

    ResourceCleanup(NativeResource owner, Runnable cleanup) {
        super(owner, QUEUE);
        this.cleanup = cleanup;
        LIVE.add(this);
    }

    void clean() {
        if (LIVE.remove(this)) {
            clear();
            cleanup.run();
        }
    }
}
