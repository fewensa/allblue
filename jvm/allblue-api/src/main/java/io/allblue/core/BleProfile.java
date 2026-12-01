package io.allblue.core;

public enum BleProfile {
    AUTO(0), IVT_FF00(1), FSC_UART(2), CUSTOM(1000);

    private final int code;

    BleProfile(int code) { this.code = code; }
    public int code() { return code; }
}
