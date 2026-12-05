package io.allblue.jni;

/** Copied UTF-8 fields from the consumed native Access result. */
public final class AccessRecord {
    public final int status;
    public final byte[] identity;
    public final byte[] protocol;

    public final byte[] message;

    public AccessRecord(int status, byte[] identity, byte[] protocol) {
        this(status, identity, protocol, null);
    }

    public AccessRecord(int status, byte[] identity, byte[] protocol, byte[] message) {
        this.status = status;
        this.identity = identity;
        this.protocol = protocol;
        this.message = message;
    }
}
