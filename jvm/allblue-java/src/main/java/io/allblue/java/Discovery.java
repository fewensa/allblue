package io.allblue.java;

import io.allblue.core.ALLBlueException;
import io.allblue.core.WatchSubscription;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import java.util.function.Supplier;

final class Discovery {
    static <T> WatchSubscription start(Supplier<T> next, Runnable release,
            Consumer<T> listener, Runnable complete, Consumer<Throwable> error) {
        return start(next, release, listener, complete, error, () -> {});
    }

    static <T> WatchSubscription start(Supplier<T> next, Runnable release,
            Consumer<T> listener, Runnable complete, Consumer<Throwable> error, Runnable cancelStart) {
        CountDownLatch cancelled = new CountDownLatch(1);
        CountDownLatch finished = new CountDownLatch(1);
        Thread worker = new Thread(() -> {
            try {
                Throwable failure = null;
                try {
                    while (cancelled.getCount() != 0) {
                        T event;
                        try { event = next.get(); }
                        catch (ALLBlueException.Disconnected end) { break; }
                        if (event == null) cancelled.await(25, TimeUnit.MILLISECONDS);
                        else if (cancelled.getCount() != 0) listener.accept(event);
                    }
                } catch (Throwable ex) {
                    failure = ex;
                } finally {
                    release.run();
                }
                if (failure == null || (cancelled.getCount() == 0 && failure instanceof ALLBlueException.Cancelled)) complete.run();
                else error.accept(failure);
            } finally { finished.countDown(); }
        }, "allblue-discovery");
        worker.setDaemon(true);
        worker.start();
        return () -> {
            cancelled.countDown();
            cancelStart.run();
            if (Thread.currentThread() == worker) return;
            boolean interrupted = false;
            while (true) {
                try { finished.await(); break; }
                catch (InterruptedException ex) { interrupted = true; }
            }
            if (interrupted) Thread.currentThread().interrupt();
        };
    }
}
