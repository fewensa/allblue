package io.allblue.core;

public enum Transport {
    ALL(0), BLE(1), CLASSIC(2), USB(3), SERIAL(4);

    private final int code;

    Transport(int code) { this.code = code; }
    public int code() { return code; }
}
