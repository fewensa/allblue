package io.allblue.core;

import java.util.Objects;

/** Selects a UUID according to the native BLE resolver's canonical matching rules. */
public final class BleUuidMatch {
    public enum Kind { EXACT, PREFIX, PATTERN }
    private final Kind kind;
    private final String value;

    private BleUuidMatch(Kind kind, String value) {
        this.kind = kind;
        this.value = Objects.requireNonNull(value);
        if (value.isEmpty()) throw new IllegalArgumentException("Empty UUID selector");
    }
    public static BleUuidMatch exact(String value) { return new BleUuidMatch(Kind.EXACT, value); }
    public static BleUuidMatch prefix(String value) { return new BleUuidMatch(Kind.PREFIX, value); }
    public static BleUuidMatch pattern(String value) { return new BleUuidMatch(Kind.PATTERN, value); }
    public Kind kind() { return kind; }
    public String value() { return value; }
}
