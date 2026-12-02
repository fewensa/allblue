package io.allblue.java;

import io.allblue.core.ALLBlueDevice;
import io.allblue.core.ALLBlueException;
import io.allblue.core.WatchSubscription;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import java.util.function.Supplier;

final class Discovery {
    static WatchSubscription start(Supplier<ALLBlueDevice> next, Runnable release,
            Consumer<ALLBlueDevice> listener, Runnable complete, Consumer<Throwable> error) {
        CountDownLatch cancelled = new CountDownLatch(1);
        CountDownLatch finished = new CountDownLatch(1);
        Thread worker = new Thread(() -> {
            try {
                Throwable failure = null;
                try {
                    while (cancelled.getCount() != 0) {
                        ALLBlueDevice device;
                        try { device = next.get(); }
                        catch (ALLBlueException.Disconnected end) { break; }
                        if (device != null) listener.accept(device);
                        else cancelled.await(25, TimeUnit.MILLISECONDS);
                    }
                } catch (Throwable ex) {
                    failure = ex;
                } finally {
                    release.run();
                }
                if (failure == null) complete.run();
                else error.accept(failure);
            } finally { finished.countDown(); }
        }, "allblue-discovery");
        worker.setDaemon(true);
        worker.start();
        return () -> {
            cancelled.countDown();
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
