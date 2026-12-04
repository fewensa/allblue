package io.allblue.core;

import java.util.Objects;

/** App response to a single PIN, confirmation, or display challenge. */
public final class PairingReply {
    public enum Decision {
        REJECT(0), ACCEPT(1), PIN(2), CANCEL(-11);

        private final int code;
        Decision(int code) { this.code = code; }
        public int code() { return code; }
    }

    private final Decision decision;
    private final String pin;

    private PairingReply(Decision decision, String pin) {
        this.decision = decision;
        this.pin = pin;
    }

    public static PairingReply reject() { return new PairingReply(Decision.REJECT, null); }
    public static PairingReply accept() { return new PairingReply(Decision.ACCEPT, null); }
    public static PairingReply pin(String text) {
        Objects.requireNonNull(text);
        int size = text.getBytes(java.nio.charset.StandardCharsets.UTF_8).length;
        if (size == 0 || size > 255 || text.indexOf('\0') >= 0)
            throw new IllegalArgumentException("Pairing PIN must contain 1–255 UTF-8 bytes and no NUL");
        return new PairingReply(Decision.PIN, text);
    }
    public static PairingReply cancel() { return new PairingReply(Decision.CANCEL, null); }

    public Decision decision() { return decision; }
    public String pin() { return pin; }
}
