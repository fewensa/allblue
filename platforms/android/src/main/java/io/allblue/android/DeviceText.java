package io.allblue.android;

/** Device descriptor text may be padded with NUL bytes by the peripheral. */
final class DeviceText {
    private DeviceText() {}

    static String sanitize(String value) {
        if (value == null) return null;
        int end = value.indexOf(0);
        if (end >= 0) value = value.substring(0, end);
        return value.isEmpty() ? null : value;
    }
}
