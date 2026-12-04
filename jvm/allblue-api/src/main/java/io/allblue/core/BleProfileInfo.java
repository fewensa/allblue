package io.allblue.core;

public final class BleProfileInfo {
    private final String serviceUuid, writeUuid, notifyUuid, flowUuid;
    private final boolean withResponse;
    private final WriteMode writeMode;
    public BleProfileInfo(String service, String write, String notify, String flow, boolean withResponse, WriteMode mode) {
        serviceUuid = service;
        writeUuid = write;
        notifyUuid = notify;
        flowUuid = flow;
        this.withResponse = withResponse;
        writeMode = mode;
    }
    public String serviceUuid() { return serviceUuid; }
    public String writeUuid() { return writeUuid; }
    public String notifyUuid() { return notifyUuid; }
    public String flowUuid() { return flowUuid; }
    public boolean writeWithResponse() { return withResponse; }
    public WriteMode writeMode() { return writeMode; }
}
