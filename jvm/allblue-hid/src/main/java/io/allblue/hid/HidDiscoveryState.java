package io.allblue.hid;

import io.allblue.jni.HidNative;
import io.allblue.jni.NativeFailure;
import java.util.function.Consumer;

/** One blocking reader. Stop wakes the read; only the reader releases the handle. */
final class HidDiscoveryState implements HidSubscription {
    private final Thread worker;
    private long handle;
    private volatile boolean cancelled;

    HidDiscoveryState(long token, Consumer<Boolean> listener, Consumer<Throwable> onError) {
        handle = token;
        worker = new Thread(() -> {
            try {
                while (!cancelled) {
                    int state = HidNative.nextDiscoveryState(token);
                    if (state < 0) break;
                    if (!cancelled) listener.accept(state != 0);
                }
            } catch (NativeFailure failure) {
                if (!cancelled) onError.accept(new HidException(failure.code, failure.getMessage()));
            } catch (Throwable failure) {
                if (!cancelled) onError.accept(failure);
            } finally {
                synchronized (this) {
                    HidNative.freeDiscoveryState(token);
                    handle = 0;
                }
            }
        }, "allblue-hid-discovery-state");
        worker.setDaemon(true);
        try { worker.start(); }
        catch (RuntimeException | Error failure) { HidNative.freeDiscoveryState(token); throw failure; }
    }

    @Override public void cancel() {
        synchronized (this) {
            cancelled = true;
            if (handle != 0) HidNative.stopDiscoveryState(handle);
        }
        if (Thread.currentThread() == worker) return;
        boolean interrupted = false;
        while (worker.isAlive()) {
            try { worker.join(); }
            catch (InterruptedException error) { interrupted = true; }
        }
        if (interrupted) Thread.currentThread().interrupt();
    }
}
