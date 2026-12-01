package io.allblue.core;

public enum ConnectionState {
    CONNECTING(0), CONNECTED(1), DISCONNECTING(2), DISCONNECTED(3);

    private final int code;

    ConnectionState(int code) { this.code = code; }
    public int code() { return code; }
}
