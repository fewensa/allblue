package io.allblue.jni;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Copied device fields shared by snapshot and callback paths. */
public final class DeviceRecord {
    public final String[] text;
    public final int[] numbers;
    public final byte[] manufacturerData;
    public final String[] services;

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
