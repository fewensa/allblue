package io.allblue.core;

import java.util.Objects;

/** First observed terminal cause. The optional diagnostic retains the native status and message. */
public final class DisconnectReason {
    public enum Kind {
        LOCAL_CLOSE, DEVICE_REMOVED, BLUETOOTH_LINK_LOST, NETWORK_LOST, PEER_CLOSED, TRANSPORT_ERROR, UNKNOWN
    }

    private final Kind kind;
    private final ALLBlueException diagnostic;

    public DisconnectReason(Kind kind, ALLBlueException diagnostic) {
        this.kind = Objects.requireNonNull(kind);
        this.diagnostic = diagnostic;
    }

    public Kind kind() { return kind; }
    public ALLBlueException diagnostic() { return diagnostic; }
}
