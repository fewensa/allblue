package io.allblue.java;

import io.allblue.core.ALLBlueException;
import io.allblue.core.WatchSubscription;
import io.allblue.jni.BleNative;
import java.util.Objects;
import java.util.function.*;

final class BleObservation<T> implements WatchSubscription {
    private final Thread worker;
    private long observer;
    private boolean cancelled;

    static <T> WatchSubscription start(LongSupplier open, LongFunction<T> next, Consumer<T> listener,
                                       Consumer<Throwable> error) {
        Objects.requireNonNull(listener);
        Objects.requireNonNull(error);
        return new BleObservation<>(next, listener, error, open);
    }

    private BleObservation(LongFunction<T> next, Consumer<T> listener, Consumer<Throwable> error, LongSupplier open) {
        worker = new Thread(() -> {
            try {
                while (!isCancelled()) {
                    T value;
                    try { value = Desktop.call(() -> next.apply(observer)); }
                    catch (ALLBlueException.Timeout retry) { continue; }
                    if (!isCancelled()) listener.accept(value);
                }
            } catch (ALLBlueException.Cancelled end) {
                // The native observer ended or the subscriber cancelled.
            } catch (Throwable failure) {
                if (!isCancelled()) error.accept(failure);
            } finally {
                synchronized (this) { BleNative.free(observer); observer = 0; }
            }
        }, "allblue-ble-observer");
        worker.setDaemon(true);
        observer = Desktop.call(open::getAsLong);
        try { worker.start(); }
        catch (RuntimeException | Error failure) { BleNative.free(observer); throw failure; }
    }

    private synchronized boolean isCancelled() { return cancelled; }

    @Override public void cancel() {
        synchronized (this) {
            cancelled = true;
            if (observer != 0) BleNative.cancel(observer);
        }
        if (Thread.currentThread() == worker) return;
        boolean interrupted = false;
        while (worker.isAlive()) {
            try { worker.join(); }
            catch (InterruptedException e) { interrupted = true; }
        }
        if (interrupted) Thread.currentThread().interrupt();
    }
}
