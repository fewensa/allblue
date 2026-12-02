package io.allblue.core;

public final class WifiHotspotInfo {
    private final String ssid;
    private final int prefixLength;
    private final String gatewayIp;
    private final NetworkBinding binding;

    public WifiHotspotInfo(String ssid,
            int prefixLength,
            String gatewayIp,
            NetworkBinding binding) {
        this.ssid = ssid;
        this.prefixLength = prefixLength;
        this.gatewayIp = gatewayIp;
        this.binding = binding;
    }

    public String ssid() { return ssid; }
    public int prefixLength() { return prefixLength; }
    public String gatewayIp() { return gatewayIp; }
    public NetworkBinding binding() { return binding; }
}
