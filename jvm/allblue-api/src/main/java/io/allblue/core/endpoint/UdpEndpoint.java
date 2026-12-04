package io.allblue.core.endpoint;

import io.allblue.core.*;

public final class UdpEndpoint implements Endpoint {
    private final String remoteHost;
    private final int remotePort;
    private final NetworkBinding bind;
    private final WifiHotspotConfig wifi;
    private final int localPort;
    private final boolean broadcast;
    private final String multicastGroup;
    private final int maxDatagramSize;

    public UdpEndpoint(String remoteHost,
            int remotePort,
            NetworkBinding bind,
            int localPort,
            boolean broadcast,
            String multicastGroup,
            int maxDatagramSize) {
        this(remoteHost, remotePort, bind, localPort, broadcast, multicastGroup, maxDatagramSize, null);
    }

    public UdpEndpoint(String remoteHost,
            int remotePort,
            NetworkBinding bind,
            int localPort,
            boolean broadcast,
            String multicastGroup,
            int maxDatagramSize, WifiHotspotConfig wifi) {
        if (remotePort < 1 || remotePort > 65535 || localPort < 0 || localPort > 65535
                || maxDatagramSize < 1 || maxDatagramSize > 65507)
            throw new IllegalArgumentException("Invalid UDP port or datagram size");
        this.remoteHost = remoteHost;
        this.remotePort = remotePort;
        this.bind = bind;
        this.wifi = wifi;
        this.localPort = localPort;
        this.broadcast = broadcast;
        this.multicastGroup = multicastGroup;
        this.maxDatagramSize = maxDatagramSize;
    }

    public String remoteHost() { return remoteHost; }
    public int remotePort() { return remotePort; }
    public WifiHotspotConfig wifi() { return wifi; }
    public NetworkBinding bind() { return bind; }
    public int localPort() { return localPort; }
    public boolean broadcast() { return broadcast; }
    public String multicastGroup() { return multicastGroup; }
    public int maxDatagramSize() { return maxDatagramSize; }

    public Transport transport() { return Transport.NET; }
    public static Builder builder(String remoteHost, int remotePort) { return new Builder(remoteHost, remotePort); }
    public static final class Builder {
        private final String remoteHost;
        private final int remotePort;
        private NetworkBinding bind;
        private WifiHotspotConfig wifi;
        private int localPort;
        private boolean broadcast;
        private String multicastGroup;
        private int maxDatagramSize = 1472;
        private Builder(String remoteHost, int remotePort) {
            this.remoteHost = remoteHost;
            this.remotePort = remotePort;
        }
        public Builder wifi(WifiHotspotConfig value) { wifi = value; return this; }
        public Builder bind(NetworkBinding value) { bind = value; return this; }
        public Builder localPort(int value) { localPort = value; return this; }
        public Builder broadcast(boolean value) { broadcast = value; return this; }
        public Builder multicastGroup(String value) { multicastGroup = value; return this; }
        public Builder maxDatagramSize(int value) { maxDatagramSize = value; return this; }
        public UdpEndpoint build() {
            return new UdpEndpoint(remoteHost, remotePort, bind, localPort, broadcast, multicastGroup, maxDatagramSize, wifi);
        }
    }
}
