package io.allblue.hid;

@FunctionalInterface
public interface HidSubscription extends AutoCloseable {
    void cancel();

    /** Throws if this discovery subscription observed a terminal provider failure. */
    default void checkStatus() {}
    @Override default void close() { cancel(); }
}
