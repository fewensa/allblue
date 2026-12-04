package io.allblue.jni;

import java.nio.charset.StandardCharsets;
import java.util.*;

/** Copied device fields shared by snapshot and callback paths. */
public final class DeviceRecord {
    public final String[] text;
    public final int[] numbers;
    public final byte[] manufacturerData;
    public final String[] services;

    public String localName, address;
    public Integer txPowerDbm;
    public List<Integer> companyIds;
    public List<byte[]> manufacturerRecords;
    public Map<String, byte[]> serviceData;

    private void advertisement(byte[] localName, byte[] address, int power) {
        this.localName = localName == null ? null : new String(localName, StandardCharsets.UTF_8);
        this.address = address == null ? null : new String(address, StandardCharsets.UTF_8);
        txPowerDbm = power == Integer.MIN_VALUE ? null : power;
        companyIds = new ArrayList<>();
        manufacturerRecords = new ArrayList<>();
        serviceData = new LinkedHashMap<>();
    }

    private void manufacturer(int companyId, byte[] data) {
        companyIds.add(companyId);
        manufacturerRecords.add(data);
    }

    private void serviceData(byte[] uuid, byte[] data) {
        serviceData.put(new String(uuid, StandardCharsets.UTF_8), data);
    }

    private DeviceRecord(byte[][] text, int[] numbers, byte[] manufacturerData, byte[][] services) {
        this.text = decode(text);
        this.numbers = numbers;
        this.manufacturerData = manufacturerData;
        this.services = decode(services);
    }

    private static String[] decode(byte[][] values) {
        return Arrays.stream(values).map(v -> v == null ? null : new String(v, StandardCharsets.UTF_8))
                .toArray(String[]::new);
    }
}
