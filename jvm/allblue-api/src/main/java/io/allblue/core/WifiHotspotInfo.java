package io.allblue.core;

public final class WifiHotspotInfo {
    private final String ssid;
    private final int prefixLength;
    private final String gatewayIp;
    private final NetworkBinding binding;

    private final String bssid;
    private final Integer rssiDbm;
    private final Integer frequencyMhz;
    private final Long seenTimestampMs;
    private final WifiBand band;

    public WifiHotspotInfo(String ssid,
            int prefixLength,
            String gatewayIp,
            NetworkBinding binding) {
        this(ssid, prefixLength, gatewayIp, binding, null, null, null, null, WifiBand.UNKNOWN);
    }

    public WifiHotspotInfo(String ssid,
            int prefixLength,
            String gatewayIp,
            NetworkBinding binding,
            String bssid, Integer rssiDbm, Integer frequencyMhz, Long seenTimestampMs, WifiBand band) {
        this.bssid = bssid;
        this.rssiDbm = rssiDbm;
        this.frequencyMhz = frequencyMhz;
        this.seenTimestampMs = seenTimestampMs;
        this.band = band;

        this.ssid = ssid;
        this.prefixLength = prefixLength;
        this.gatewayIp = gatewayIp;
        this.binding = binding;
    }

    public String bssid() { return bssid; }
    public Integer rssiDbm() { return rssiDbm; }
    public Integer frequencyMhz() { return frequencyMhz; }
    public Long seenTimestampMs() { return seenTimestampMs; }
    public WifiBand band() { return band; }
    public String ssid() { return ssid; }
    public int prefixLength() { return prefixLength; }
    public String gatewayIp() { return gatewayIp; }
    public NetworkBinding binding() { return binding; }
}
