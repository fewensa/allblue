package io.allblue.core;

/** Observed ATT, platform write and IVT peer limits are independent and may be absent. */
public final class BleMtu {
    private final Integer attMtu, maxWritePayload, peerLimit;
    private final int effectivePayload;
    public BleMtu(Integer attMtu, Integer maxWritePayload, Integer peerLimit, int effectivePayload) {
        this.attMtu = attMtu;
        this.maxWritePayload = maxWritePayload;
        this.peerLimit = peerLimit;
        this.effectivePayload = effectivePayload;
    }
    public Integer attMtu() { return attMtu; }
    public Integer maxWritePayload() { return maxWritePayload; }
    public Integer peerLimit() { return peerLimit; }
    public int effectivePayload() { return effectivePayload; }
}
