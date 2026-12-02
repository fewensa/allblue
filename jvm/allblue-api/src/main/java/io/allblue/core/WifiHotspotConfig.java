package io.allblue.core;

import java.time.Duration;

public final class WifiHotspotConfig {
    private final String ssid;
    private final SsidMatch match;
    private final String passphrase;
    private final WifiSecurity security;
    private final boolean joinOnce;
    private final Duration timeout;

    public WifiHotspotConfig(String ssid,
            SsidMatch match,
            String passphrase,
            WifiSecurity security,
            boolean joinOnce,
            Duration timeout) {
        this.ssid = ssid;
        this.match = match;
        this.passphrase = passphrase;
        this.security = security;
        this.joinOnce = joinOnce;
        this.timeout = timeout;
    }

    public String ssid() { return ssid; }
    public SsidMatch match() { return match; }
    public String passphrase() { return passphrase; }
    public WifiSecurity security() { return security; }
    public boolean joinOnce() { return joinOnce; }
    public Duration timeout() { return timeout; }
}
