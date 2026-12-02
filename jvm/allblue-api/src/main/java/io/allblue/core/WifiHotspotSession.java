package io.allblue.core;

public interface WifiHotspotSession extends AutoCloseable {
    WifiHotspotInfo info();
    @Override void close();
}
