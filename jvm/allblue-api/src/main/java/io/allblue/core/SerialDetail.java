package io.allblue.core;

public final class SerialDetail implements DeviceDetail {
    private final String path;
    private final int vid;
    private final int pid;
    private final String serialNumber;

    public SerialDetail(String path, int vid, int pid, String serialNumber) {
        this.path = path;
        this.vid = vid;
        this.pid = pid;
        this.serialNumber = serialNumber;
    }
    public String path() { return path; }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public String serialNumber() { return serialNumber; }
}
