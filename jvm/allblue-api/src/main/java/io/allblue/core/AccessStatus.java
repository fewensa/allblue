package io.allblue.core;

/** Host readiness or the typed outcome of a user-initiated Access request. */
public enum AccessStatus {
    READY, PERMISSION_NEEDED, SELECTION_NEEDED, PAIRING_NEEDED, POWERED_OFF,
    DENIED, UNSUPPORTED, REQUIRES_OPERATION, UNKNOWN, CANCELLED, TIMEOUT,
    MISSING_CONFIGURATION, UNAVAILABLE;

    public static AccessStatus fromCode(int code) {
        AccessStatus[] statuses = values();
        return code >= 0 && code < statuses.length ? statuses[code] : UNKNOWN;
    }
}
