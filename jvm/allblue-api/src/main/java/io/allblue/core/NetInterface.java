package io.allblue.core;

/** One IPv4 address on an up network interface. */
public final class NetInterface {
    public enum Kind { UNKNOWN, WIFI, ETHERNET, CELLULAR, LOOPBACK, TUNNEL }

    private final NetworkBinding binding;
    private final int prefixLength;
    private final Kind kind;

    public NetInterface(NetworkBinding binding, int prefixLength, Kind kind) {
        this.binding = binding;
        this.prefixLength = prefixLength;
        this.kind = kind;
    }

    public NetworkBinding binding() { return binding; }
    public int prefixLength() { return prefixLength; }
    public Kind kind() { return kind; }
}
