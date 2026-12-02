package io.allblue.core;

public final class TcpKeepalive {
    private final int idleSeconds;
    private final int intervalSeconds;
    private final int retries;

    public TcpKeepalive(int idleSeconds,
            int intervalSeconds,
            int retries) {
        if (idleSeconds <= 0 || intervalSeconds <= 0 || retries <= 0) throw new IllegalArgumentException("keepalive");
        this.idleSeconds = idleSeconds;
        this.intervalSeconds = intervalSeconds;
        this.retries = retries;
    }

    public int idleSeconds() { return idleSeconds; }
    public int intervalSeconds() { return intervalSeconds; }
    public int retries() { return retries; }
    public TcpKeepalive() { this(10, 3, 3); }
}
