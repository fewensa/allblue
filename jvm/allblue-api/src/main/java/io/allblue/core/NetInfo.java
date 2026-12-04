package io.allblue.core;

/** Socket addresses observed after TCP connect. Missing observations are null. */
public final class NetInfo {
    private final String localIp, remoteIp;
    private final Integer localPort, remotePort;
    private final Long localScopeId, remoteScopeId;

    public NetInfo(String localIp, Integer localPort, Long localScopeId,
                   String remoteIp, Integer remotePort, Long remoteScopeId) {
        this.localIp = localIp;
        this.localPort = localPort;
        this.localScopeId = localScopeId;
        this.remoteIp = remoteIp;
        this.remotePort = remotePort;
        this.remoteScopeId = remoteScopeId;
    }
    public String localIp() { return localIp; }
    public Integer localPort() { return localPort; }
    public Long localScopeId() { return localScopeId; }
    public String remoteIp() { return remoteIp; }
    public Integer remotePort() { return remotePort; }
    public Long remoteScopeId() { return remoteScopeId; }
}
