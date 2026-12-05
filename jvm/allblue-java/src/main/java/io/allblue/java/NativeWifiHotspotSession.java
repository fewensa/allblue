package io.allblue.java;

import io.allblue.core.ALLBlueException;
import io.allblue.core.WatchSubscription;
import io.allblue.core.WifiHotspotInfo;
import io.allblue.core.WifiHotspotSession;
import io.allblue.core.WifiHotspotState;
import io.allblue.jni.NativeResource;
import io.allblue.jni.NetNative;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.function.Consumer;

final class NativeWifiHotspotSession implements WifiHotspotSession {
    private static final class Watch {
        WatchSubscription task;
    }

    private final WifiHotspotInfo info;
    private final NativeResource session;
    private final Set<Watch> watches = new HashSet<>();
    private final CompletableFuture<Void> drained = new CompletableFuture<>();
    private final ThreadLocal<Boolean> delivering = new ThreadLocal<>();
    private volatile boolean closed;

    NativeWifiHotspotSession(WifiHotspotInfo info, NativeResource session) {
        this.info = info;
        this.session = session;
    }

    @Override public WifiHotspotInfo info() { return info; }
    @Override public boolean isClosed() { return closed; }

    @Override public WatchSubscription watchState(Consumer<WifiHotspotState> listener,
            Runnable onComplete, Consumer<Throwable> onError) {
        Objects.requireNonNull(listener);
        Objects.requireNonNull(onComplete);
        Objects.requireNonNull(onError);
        synchronized (this) {
            if (!closed) return startWatch(listener, onComplete, onError);
        }
        deliver(onComplete);
        return () -> {};
    }

    private WatchSubscription startWatch(Consumer<WifiHotspotState> listener,
            Runnable onComplete, Consumer<Throwable> onError) {
        long handle = session.use(NetNative::watchState);
        NativeResource state = new NativeResource(handle, NetNative::cancelState, NetNative::freeState,
                e -> ALLBlueException.fromStatus(e.code, e.getMessage()));
        Watch watch = new Watch();
        try {
            watch.task = Discovery.start(() -> {
                int value = state.inspect(NetNative::nextState, () -> -1);
                if (value == -1) throw new ALLBlueException.Disconnected("Hotspot watch ended");
                return value < 0 ? null : WifiHotspotState.values()[value];
            }, state::close, value -> deliverState(listener, value),
                    () -> complete(watch, onComplete), failure -> complete(watch, () -> {
                if (closed) onComplete.run();
                else onError.accept(failure);
            }), state::close);
            watches.add(watch);
            return watch.task;
        } catch (RuntimeException | Error failure) {
            state.close();
            throw failure;
        }
    }

    private void deliverState(Consumer<WifiHotspotState> listener, WifiHotspotState value) {
        // Close uses the same gate before taking a snapshot of workers to drain.
        synchronized (this) {
            if (closed) return;
            delivering.set(true);
        }
        try { listener.accept(value); }
        finally { delivering.remove(); }
    }

    private void complete(Watch watch, Runnable callback) {
        try { deliver(callback); }
        finally {
            synchronized (this) { watches.remove(watch); }
        }
    }

    private void deliver(Runnable callback) {
        if (delivering.get() != null) {
            callback.run();
        } else {
            delivering.set(true);
            try { callback.run(); } finally { delivering.remove(); }
        }
    }

    @Override public void close() {
        List<Watch> pending = null;
        synchronized (this) {
            if (!closed) {
                closed = true;
                pending = new ArrayList<>(watches);
            }
        }
        boolean fromCallback = delivering.get() != null;
        if (pending != null) {
            if (fromCallback) {
                List<Watch> snapshot = pending;
                // The worker must exit the callback before it can finish and be drained.
                new Thread(() -> finishClose(snapshot), "allblue-hotspot-close").start();
            } else {
                finishClose(pending);
            }
        }
        if (!fromCallback) {
            try { drained.join(); }
            catch (CompletionException failure) {
                if (failure.getCause() instanceof RuntimeException) throw (RuntimeException)failure.getCause();
                if (failure.getCause() instanceof Error) throw (Error)failure.getCause();
                throw failure;
            }
        }
    }

    private void finishClose(List<Watch> pending) {
        try {
            try { session.close(); }
            finally {
                for (Watch watch : pending) watch.task.cancel();
            }
            drained.complete(null);
        } catch (RuntimeException | Error failure) {
            drained.completeExceptionally(failure);
        }
    }
}
