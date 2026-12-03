package io.allblue.core;

import java.time.Duration;

public final class UdpProbeSpec {
    private final int port;
    private final byte[] payload;
    private final UdpProbeTarget target;
    private final String host;
    private final Duration interval;
    private final int responsePort;

    public UdpProbeSpec(int port,
            byte[] payload,
            UdpProbeTarget target,
            String host,
            Duration interval,
            int responsePort) {
        if (port < 1 || port > 65535 || responsePort < 0 || responsePort > 65535)
            throw new IllegalArgumentException("Invalid probe port");
        this.port = port;
        this.payload = payload.clone();
        this.target = target;
        this.host = host;
        this.interval = interval;
        this.responsePort = responsePort;
    }

    public int port() { return port; }
    public byte[] payload() { return payload.clone(); }
    public UdpProbeTarget target() { return target; }
    public String host() { return host; }
    public Duration interval() { return interval; }
    public int localPort() { return responsePort; }
    public int responsePort() { return responsePort; }
}
