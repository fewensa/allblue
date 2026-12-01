package io.allblue.core;

public final class UsbDetail implements DeviceDetail {
    private final int vid;
    private final int pid;
    private final int interfaceNumber;
    private final String serialNumber;

    public UsbDetail(int vid, int pid, int interfaceNumber, String serialNumber) {
        this.vid = vid;
        this.pid = pid;
        this.interfaceNumber = interfaceNumber;
        this.serialNumber = serialNumber;
    }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public int interfaceNumber() { return interfaceNumber; }
    public String serialNumber() { return serialNumber; }
}
