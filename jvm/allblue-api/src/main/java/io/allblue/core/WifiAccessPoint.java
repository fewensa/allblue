package io.allblue.core;

public final class WifiAccessPoint {
    private final String ssid;
    private final WifiSecurity security;

    private final String bssid;
    private final Integer rssiDbm;
    private final Integer frequencyMhz;
    private final Long seenTimestampMs;
    private final WifiBand band;

    public WifiAccessPoint(String ssid,
            WifiSecurity security) {
        this(ssid, security, null, null, null, null, WifiBand.UNKNOWN);
    }

    public WifiAccessPoint(String ssid,
            WifiSecurity security,
            String bssid, Integer rssiDbm, Integer frequencyMhz, Long seenTimestampMs, WifiBand band) {
        this.bssid = bssid;
        this.rssiDbm = rssiDbm;
        this.frequencyMhz = frequencyMhz;
        this.seenTimestampMs = seenTimestampMs;
        this.band = band;

        this.ssid = ssid;
        this.security = security;
    }

    public String bssid() { return bssid; }
    public Integer rssiDbm() { return rssiDbm; }
    public Integer frequencyMhz() { return frequencyMhz; }
    public Long seenTimestampMs() { return seenTimestampMs; }
    public WifiBand band() { return band; }
    public String ssid() { return ssid; }
    public WifiSecurity security() { return security; }
}
