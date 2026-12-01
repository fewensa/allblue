package io.allblue.jni;

import java.util.Objects;
import java.util.concurrent.*;
import java.util.function.Consumer;

/** Serial delivery permits a listener to cancel itself or close its channel. */
public final class Delivery<T> {
    private static final ThreadLocal<Boolean> IN_LISTENER = new ThreadLocal<>();
    private final ExecutorService queue = Executors.newSingleThreadExecutor(job -> {
        Thread thread = new Thread(job, "allblue-events");
        thread.setDaemon(true);
        return thread;
    });
    private final Consumer<T> listener;
    private volatile boolean stopped;

    public Delivery(Consumer<T> listener) { this.listener = Objects.requireNonNull(listener); }

    public synchronized void offer(T value) {
        if (stopped) return;
        queue.execute(() -> {
            if (stopped) return;
            IN_LISTENER.set(true);
            try { listener.accept(value); }
            finally { IN_LISTENER.remove(); }
        });
    }

    public synchronized void stop() { stopped = true; queue.shutdown(); }

    synchronized void finish() { queue.shutdown(); }
    boolean finished() { return queue.isTerminated(); }

    public void drain() {
        if (Boolean.TRUE.equals(IN_LISTENER.get())) return;
        boolean interrupted = false;
        while (!queue.isTerminated()) {
            try { queue.awaitTermination(1, TimeUnit.DAYS); }
            catch (InterruptedException e) { interrupted = true; }
        }
        if (interrupted) Thread.currentThread().interrupt();
    }

    public Runnable subscription(Runnable unregister) {
        return new Runnable() {
            private boolean cancelled;
            @Override public void run() {
                synchronized (this) {
                    if (!cancelled) {
                        unregister.run();
                        stop();
                        cancelled = true;
                    }
                }
                drain();
            }
        };
    }
}
