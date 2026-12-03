package io.allblue.core;

/** Stable native status codes returned by ALLBlueException.code(). */
public final class ErrorCode {
    private ErrorCode() {}

    public static final int INVALID_ARGUMENT = -1;
    public static final int NOT_FOUND = -2;
    public static final int PERMISSION = -3;
    public static final int TIMEOUT = -4;
    public static final int DISCONNECTED = -5;
    public static final int PACKET_TOO_BIG = -6;
    public static final int UNSUPPORTED = -7;
    public static final int BUSY = -8;
    public static final int IO = -9;
    public static final int INTERNAL = -10;
    public static final int CANCELLED = -11;
}
