package io.allblue.core;

import java.util.List;

public final class ClassicDetail implements DeviceDetail {
    private final boolean paired;
    private final int rssi;
    private final List<String> serviceUuids;

    public ClassicDetail(boolean paired, int rssi, List<String> serviceUuids) {
        this.paired = paired;
        this.rssi = rssi;
        this.serviceUuids = List.copyOf(serviceUuids);
    }
    public boolean paired() { return paired; }
    public int rssi() { return rssi; }
    public List<String> serviceUuids() { return serviceUuids; }
}
