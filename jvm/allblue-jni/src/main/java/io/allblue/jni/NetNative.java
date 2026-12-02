package io.allblue.jni;

/** Values and callbacks for the native network ABI. Text arguments are UTF-8. */
public final class NetNative {
    static { CoreNative.initialize(); }
    private NetNative() {}
    public interface Listener {
        void receive(byte[][] fields, long[] numbers, byte[] response, byte[][] keys, byte[][] values);
    }
    public static native long openTcp(byte[] host, int port, long timeout, boolean noDelay,
        boolean keepalive, int idle, int interval, int retries, int receive, int send,
        byte[] name, long index, byte[] localIp, long handle);
    public static native long openUdp(byte[] host, int port, int localPort, boolean broadcast,
        byte[] group, int maxDatagram, byte[] name, long index, byte[] localIp, long handle);
    public static native long discover(byte[] name, long index, byte[] localIp, long handle,
        byte[][] probeHosts, byte[][] payloads, int[] probeFields, byte[][] services,
        byte[][] candidateHosts, int[] candidatePorts, byte[] destination, Listener listener);
    public static native void scan(long timeout, Listener listener);
    public static native void current(Listener listener);
    public static native long connect(byte[] ssid, boolean prefix, byte[] passphrase, int security,
        boolean persistent, long timeout, Listener listener);
    public static native void closeSession(long session);
}
