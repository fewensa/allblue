package io.allblue.core;

import java.util.function.Consumer;

public interface WifiHotspotSession extends AutoCloseable {
    WifiHotspotInfo info();
    default boolean isClosed() { return false; }
    /** Observe the original association until the session closes, is lost, or the watch is cancelled. */
    default WatchSubscription watchState(Consumer<WifiHotspotState> listener, Runnable onComplete,
            Consumer<Throwable> onError) {
        throw new ALLBlueException.Unsupported("Hotspot state observation is unavailable");
    }

    default WatchSubscription watchState(Consumer<WifiHotspotState> listener) {
        return watchState(listener, () -> {}, error -> {
            Thread thread = Thread.currentThread();
            thread.getUncaughtExceptionHandler().uncaughtException(thread, error);
        });
    }

    @Override void close();
}
