package io.allblue.core;

/** Ordered service and characteristic constraints. Null selectors are omitted. */
public final class BleProfileCandidate {
    private final BleUuidMatch service, write, notify, flow;
    public BleProfileCandidate(BleUuidMatch service, BleUuidMatch write, BleUuidMatch notify, BleUuidMatch flow) {
        this.service = service;
        this.write = write;
        this.notify = notify;
        this.flow = flow;
    }
    public BleUuidMatch service() { return service; }
    public BleUuidMatch write() { return write; }
    public BleUuidMatch notification() { return notify; }
    public BleUuidMatch flow() { return flow; }
}
