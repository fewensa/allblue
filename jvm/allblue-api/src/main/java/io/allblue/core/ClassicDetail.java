package io.allblue.core;

import java.util.*;

public final class ClassicDetail implements DeviceDetail {
    private final boolean paired;
    private final int rssi;
    private final List<String> serviceUuids;

    public ClassicDetail(boolean paired, int rssi, List<String> serviceUuids) {
        this.paired = paired;
        this.rssi = rssi;
        List<String> copy = new ArrayList<>(serviceUuids);
        copy.forEach(Objects::requireNonNull);
        this.serviceUuids = Collections.unmodifiableList(copy);
    }
    public boolean paired() { return paired; }
    public int rssi() { return rssi; }
    public List<String> serviceUuids() { return serviceUuids; }
}
