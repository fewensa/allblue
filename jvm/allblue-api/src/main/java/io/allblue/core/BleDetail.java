package io.allblue.core;

import java.util.*;

public final class BleDetail implements DeviceDetail {
    private final int rssi;
    private final boolean connectable;
    private final int manufacturerCompanyId;
    private final byte[] manufacturerData;
    private final List<String> serviceUuids;

    public BleDetail(int rssi, boolean connectable, int manufacturerCompanyId, byte[] manufacturerData, List<String> serviceUuids) {
        this.rssi = rssi;
        this.connectable = connectable;
        this.manufacturerCompanyId = manufacturerCompanyId;
        this.manufacturerData = manufacturerData.clone();
        List<String> copy = new ArrayList<>(serviceUuids);
        copy.forEach(Objects::requireNonNull);
        this.serviceUuids = Collections.unmodifiableList(copy);
    }
    public int rssi() { return rssi; }
    public boolean connectable() { return connectable; }
    public int manufacturerCompanyId() { return manufacturerCompanyId; }
    public byte[] manufacturerData() { return manufacturerData.clone(); }
    public List<String> serviceUuids() { return serviceUuids; }
}
