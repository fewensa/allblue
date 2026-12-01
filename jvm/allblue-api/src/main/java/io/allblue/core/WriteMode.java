package io.allblue.core;

public enum WriteMode {
    DEFAULT(0), SINGLE_PACKET(1), CHUNKED(2), IVT_FF03(3), CUSTOM_FLOW(1000);

    private final int code;

    WriteMode(int code) { this.code = code; }
    public int code() { return code; }
}
