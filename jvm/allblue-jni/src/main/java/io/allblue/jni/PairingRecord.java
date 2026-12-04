package io.allblue.jni;

/** Copied challenge fields. No native buffer is retained by the application. */
public final class PairingRecord {
    public final long ticket;
    public final int kind;
    public final int passkey;
    public final byte[] peer;
    public final byte[] display;

    public PairingRecord(long ticket, int kind, int passkey, byte[] peer, byte[] display) {
        this.ticket = ticket;
        this.kind = kind;
        this.passkey = passkey;
        this.peer = peer;
        this.display = display;
    }
}
