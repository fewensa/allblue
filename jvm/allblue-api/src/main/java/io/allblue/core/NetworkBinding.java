package io.allblue.core;

public final class NetworkBinding {
    private final String interfaceName;
    private final long interfaceIndex;
    private final String localIp;
    private final long networkHandle;

    public NetworkBinding(String interfaceName,
            long interfaceIndex,
            String localIp,
            long networkHandle) {
        if (interfaceIndex < 0 || interfaceIndex > 0xffffffffL) throw new IllegalArgumentException("interfaceIndex");
        this.interfaceName = interfaceName;
        this.interfaceIndex = interfaceIndex;
        this.localIp = localIp;
        this.networkHandle = networkHandle;
    }

    public String interfaceName() { return interfaceName; }
    public long interfaceIndex() { return interfaceIndex; }
    public String localIp() { return localIp; }
    public long networkHandle() { return networkHandle; }
}
