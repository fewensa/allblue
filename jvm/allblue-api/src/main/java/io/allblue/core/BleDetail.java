package io.allblue.core;

import java.util.*;

public final class BleDetail implements DeviceDetail {
    /** A single raw manufacturer frame; the same company may appear more than once. */
    public static final class ManufacturerRecord {
        private final int companyId;
        private final byte[] data;
        public ManufacturerRecord(int companyId, byte[] data) {
            this.companyId = companyId;
            this.data = data.clone();
        }
        public int companyId() { return companyId; }
        public byte[] data() { return data.clone(); }
    }

    private final String localName, address;
    private final Integer txPowerDbm;
    private final List<ManufacturerRecord> manufacturerRecords;
    private final Map<String, byte[]> serviceData;
    private final int rssi;
    private final boolean connectable;
    private final int manufacturerCompanyId;
    private final byte[] manufacturerData;
    private final List<String> serviceUuids;

    public BleDetail(int rssi, boolean connectable, int manufacturerCompanyId, byte[] manufacturerData, List<String> serviceUuids) {
        this(rssi, connectable, manufacturerCompanyId, manufacturerData, serviceUuids, null, null, null,
                manufacturerData.length == 0 && manufacturerCompanyId == 0 ? Collections.emptyList() :
                        Collections.singletonList(new ManufacturerRecord(manufacturerCompanyId, manufacturerData)),
                Collections.emptyMap());
    }
    public BleDetail(int rssi, boolean connectable, int manufacturerCompanyId, byte[] manufacturerData,
                     List<String> serviceUuids, String localName, String address, Integer txPowerDbm,
                     List<ManufacturerRecord> manufacturerRecords, Map<String, byte[]> serviceData) {
        this.localName = localName;
        this.address = address;
        this.txPowerDbm = txPowerDbm;
        this.manufacturerRecords = Collections.unmodifiableList(new ArrayList<>(manufacturerRecords));
        this.serviceData = copy(serviceData);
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
    public String localName() { return localName; }
    public String address() { return address; }
    public Integer txPowerDbm() { return txPowerDbm; }
    public List<ManufacturerRecord> manufacturerRecords() { return manufacturerRecords; }
    public Map<String, byte[]> serviceData() { return copy(serviceData); }

    private static Map<String, byte[]> copy(Map<String, byte[]> values) {
        Map<String, byte[]> result = new LinkedHashMap<>();
        values.forEach((key, value) -> result.put(key, value.clone()));
        return Collections.unmodifiableMap(result);
    }
}
