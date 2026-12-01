package io.allblue.hid;

public final class HidInputReport {
    private final int reportId;
    private final byte[] data;

    public HidInputReport(int reportId, byte[] data) {
        this.reportId = reportId;
        this.data = data.clone();
    }
    public int reportId() { return reportId; }
    public byte[] data() { return data.clone(); }
}
