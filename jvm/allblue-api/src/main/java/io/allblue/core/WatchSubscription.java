package io.allblue.core;

@FunctionalInterface
public interface WatchSubscription extends AutoCloseable {
    void cancel();
    @Override default void close() { cancel(); }
}
