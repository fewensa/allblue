package io.allblue.core;

public final class WifiAccessPoint {
    private final String ssid;
    private final WifiSecurity security;

    public WifiAccessPoint(String ssid,
            WifiSecurity security) {
        this.ssid = ssid;
        this.security = security;
    }

    public String ssid() { return ssid; }
    public WifiSecurity security() { return security; }
}
