package io.allblue.hid;

public final class HidException extends RuntimeException {
    private final int code;
    HidException(int code, String message) { super(message); this.code = code; }
    public int code() { return code; }
}
