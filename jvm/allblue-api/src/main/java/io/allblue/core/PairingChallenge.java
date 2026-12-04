package io.allblue.core;

import java.util.Objects;

/** One single-use challenge for the exact Classic device being paired. */
public final class PairingChallenge {
    public enum Kind { REQUEST_PIN, CONFIRM, DISPLAY_PIN }

    private final Kind kind;
    private final String deviceId;
    private final Integer passkey;
    private final String displayPin;

    public PairingChallenge(Kind kind, String deviceId, Integer passkey, String displayPin) {
        this.kind = Objects.requireNonNull(kind);
        this.deviceId = Objects.requireNonNull(deviceId);
        this.passkey = passkey;
        this.displayPin = displayPin;
    }

    public Kind kind() { return kind; }
    public String deviceId() { return deviceId; }
    public Integer passkey() { return passkey; }
    public String displayPin() { return displayPin; }
}
