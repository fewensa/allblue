package io.allblue.hid;

@FunctionalInterface
public interface HidSubscription extends AutoCloseable {
    void cancel();
    @Override default void close() { cancel(); }
}
