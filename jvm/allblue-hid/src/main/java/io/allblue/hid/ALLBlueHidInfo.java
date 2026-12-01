package io.allblue.hid;

public final class ALLBlueHidInfo {
    private final String id;
    private final String path;
    private final String serialNumber;
    private final String manufacturer;
    private final String product;
    private final int vid;
    private final int pid;
    private final int releaseNumber;
    private final int usagePage;
    private final int usage;
    private final int busType;
    private final int maxInputReportLength;
    private final int maxOutputReportLength;
    private final int maxFeatureReportLength;

    public ALLBlueHidInfo(String id, String path, String serialNumber, String manufacturer, String product, int vid, int pid, int releaseNumber, int usagePage, int usage, int busType, int maxInputReportLength, int maxOutputReportLength, int maxFeatureReportLength) {
        this.id = id;
        this.path = path;
        this.serialNumber = serialNumber;
        this.manufacturer = manufacturer;
        this.product = product;
        this.vid = vid;
        this.pid = pid;
        this.releaseNumber = releaseNumber;
        this.usagePage = usagePage;
        this.usage = usage;
        this.busType = busType;
        this.maxInputReportLength = maxInputReportLength;
        this.maxOutputReportLength = maxOutputReportLength;
        this.maxFeatureReportLength = maxFeatureReportLength;
    }
    public String id() { return id; }
    public String path() { return path; }
    public String serialNumber() { return serialNumber; }
    public String manufacturer() { return manufacturer; }
    public String product() { return product; }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public int releaseNumber() { return releaseNumber; }
    public int usagePage() { return usagePage; }
    public int usage() { return usage; }
    public int busType() { return busType; }
    public int maxInputReportLength() { return maxInputReportLength; }
    public int maxOutputReportLength() { return maxOutputReportLength; }
    public int maxFeatureReportLength() { return maxFeatureReportLength; }
}
