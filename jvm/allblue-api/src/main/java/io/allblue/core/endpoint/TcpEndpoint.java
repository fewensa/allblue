package io.allblue.core.endpoint;

import io.allblue.core.*;
import java.time.Duration;

public final class TcpEndpoint implements Endpoint {
    private final String host;
    private final int port;
    private final NetworkBinding bind;
    private final WifiHotspotConfig wifi;
    private final Duration connectTimeout;
    private final boolean noDelay;
    private final TcpKeepalive keepalive;
    private final int receiveBufferSize;
    private final int sendBufferSize;

    private final int readBufferCapacity;
    private final OverflowPolicy overflowPolicy;

    public TcpEndpoint(String host,
            int port,
            NetworkBinding bind,
            Duration connectTimeout,
            boolean noDelay,
            TcpKeepalive keepalive,
            int receiveBufferSize,
            int sendBufferSize) {
        this(host, port, bind, connectTimeout, noDelay, keepalive, receiveBufferSize, sendBufferSize, 0, OverflowPolicy.DEFAULT);
    }

    public TcpEndpoint(String host,
            int port,
            NetworkBinding bind,
            Duration connectTimeout,
            boolean noDelay,
            TcpKeepalive keepalive,
            int receiveBufferSize,
            int sendBufferSize,
            int readBufferCapacity, OverflowPolicy overflowPolicy) {
        this(host, port, bind, connectTimeout, noDelay, keepalive, receiveBufferSize, sendBufferSize, readBufferCapacity, overflowPolicy, null);
    }

    public TcpEndpoint(String host,
            int port,
            NetworkBinding bind,
            Duration connectTimeout,
            boolean noDelay,
            TcpKeepalive keepalive,
            int receiveBufferSize,
            int sendBufferSize,
            int readBufferCapacity, OverflowPolicy overflowPolicy, WifiHotspotConfig wifi) {
        this.readBufferCapacity = readBufferCapacity;
        this.overflowPolicy = overflowPolicy;

        if (port < 1 || port > 65535 || receiveBufferSize < 0 || sendBufferSize < 0 || readBufferCapacity < 0)
            throw new IllegalArgumentException("Invalid TCP port or buffer size");
        this.host = host;
        this.port = port;
        this.bind = bind;
        this.wifi = wifi;
        this.connectTimeout = connectTimeout;
        this.noDelay = noDelay;
        this.keepalive = keepalive;
        this.receiveBufferSize = receiveBufferSize;
        this.sendBufferSize = sendBufferSize;
    }

    public int readBufferCapacity() { return readBufferCapacity; }
    public OverflowPolicy overflowPolicy() { return overflowPolicy; }
    public String host() { return host; }
    public int port() { return port; }
    public WifiHotspotConfig wifi() { return wifi; }
    public NetworkBinding bind() { return bind; }
    public Duration connectTimeout() { return connectTimeout; }
    public boolean noDelay() { return noDelay; }
    public TcpKeepalive keepalive() { return keepalive; }
    public int receiveBufferSize() { return receiveBufferSize; }
    public int sendBufferSize() { return sendBufferSize; }

    public Transport transport() { return Transport.NET; }
    public static Builder builder(String host, int port) { return new Builder(host, port); }
    public static final class Builder {
        private final String host;
        private final int port;
        private NetworkBinding bind;
        private WifiHotspotConfig wifi;
        private Duration connectTimeout = Duration.ofSeconds(5);
        private boolean noDelay = true;
        private TcpKeepalive keepalive = new TcpKeepalive();
        private int receiveBufferSize;
        private int sendBufferSize;
        private int readBufferCapacity;
        private OverflowPolicy overflowPolicy = OverflowPolicy.DEFAULT;
        private Builder(String host, int port) {
            this.host = host;
            this.port = port;
        }
        public Builder wifi(WifiHotspotConfig value) { wifi = value; return this; }
        public Builder bind(NetworkBinding value) { bind = value; return this; }
        public Builder connectTimeout(Duration value) { connectTimeout = value; return this; }
        public Builder noDelay(boolean value) { noDelay = value; return this; }
        public Builder keepalive(TcpKeepalive value) { keepalive = value; return this; }
        public Builder receiveBufferSize(int value) { receiveBufferSize = value; return this; }
        public Builder readBufferCapacity(int value) { readBufferCapacity = value; return this; }
        public Builder overflowPolicy(OverflowPolicy value) { overflowPolicy = value; return this; }
        public Builder sendBufferSize(int value) { sendBufferSize = value; return this; }
        public TcpEndpoint build() {
            return new TcpEndpoint(host, port, bind, connectTimeout, noDelay, keepalive, receiveBufferSize, sendBufferSize, readBufferCapacity, overflowPolicy, wifi);
        }
    }
}
