package io.allblue.jni;

/** Values and callbacks for the native network ABI. Text arguments are UTF-8. */
public final class NetNative {
    static { CoreNative.initialize(); }
    private NetNative() {}
    public interface Listener {
        void receive(byte[][] fields, long[] numbers, byte[] response, byte[][] keys, byte[][] values);
        default void finished(int status, byte[] diagnostic) {}
    }
    public static native void channelNetInfo(long channel, Listener listener);
    public static long openTcp(byte[] host, int port, long timeout, boolean noDelay,
        boolean keepalive, int idle, int interval, int retries, int receive, int send,
        byte[] name, long index, byte[] localIp, long handle) {
        return openTcp(host, port, timeout, noDelay, keepalive, idle, interval, retries, receive, send,
                0, 0, name, index, localIp, handle);
    }
    public static native long openTcp(byte[] host, int port, long timeout, boolean noDelay,
        boolean keepalive, int idle, int interval, int retries, int receive, int send, int capacity, int overflow,
        byte[] name, long index, byte[] localIp, long handle);
    public static native long openTcpWifi(byte[] host, int port, long timeout, boolean noDelay,
        boolean keepalive, int idle, int interval, int retries, int receive, int send, int capacity, int overflow,
        byte[] name, long index, byte[] localIp, long handle,
        byte[] ssid, boolean prefix, byte[] passphrase, int security, boolean persistent, long wifiTimeout,
        long control, boolean interactive);
    public static native long openTcpControlled(byte[] host, int port, long timeout, boolean noDelay,
        boolean keepalive, int idle, int interval, int retries, int receive, int send, int capacity, int overflow,
        byte[] name, long index, byte[] localIp, long handle, long control, boolean interactive);
    public static native long openUdp(byte[] host, int port, int localPort, boolean broadcast,
        byte[] group, int maxDatagram, byte[] name, long index, byte[] localIp, long handle);
    public static native long openUdpWifi(byte[] host, int port, int localPort, boolean broadcast,
        byte[] group, int maxDatagram, byte[] name, long index, byte[] localIp, long handle,
        byte[] ssid, boolean prefix, byte[] passphrase, int security, boolean persistent, long wifiTimeout,
        long control, boolean interactive);
    public static native long openUdpControlled(byte[] host, int port, int localPort, boolean broadcast,
        byte[] group, int maxDatagram, byte[] name, long index, byte[] localIp, long handle, long control, boolean interactive);
    public static native long tcpEndpointOperation(byte[] host, int port, long timeout, boolean noDelay,
        boolean keepalive, int idle, int interval, int retries, int receive, int send, int capacity, int overflow,
        byte[] name, long index, byte[] localIp, long handle,
        byte[] ssid, boolean prefix, byte[] passphrase, int security, boolean persistent, long wifiTimeout,
        long control, boolean interactive, int operation);
    public static native long udpEndpointOperation(byte[] host, int port, int localPort, boolean broadcast,
        byte[] group, int maxDatagram, byte[] name, long index, byte[] localIp, long handle,
        byte[] ssid, boolean prefix, byte[] passphrase, int security, boolean persistent, long wifiTimeout,
        long control, boolean interactive, int operation);
    public static long discover(byte[] name, long index, byte[] localIp, long handle,
        byte[][] probeHosts, byte[][] payloads, int[] probeFields, byte[][] services,
        byte[][] candidateHosts, int[] candidatePorts, byte[] destination, Listener listener) {
        return discover(name, index, localIp, handle, probeHosts, payloads, probeFields, services,
                candidateHosts, candidatePorts, destination, true, listener);
    }
    public static native long discover(byte[] name, long index, byte[] localIp, long handle,
        byte[][] probeHosts, byte[][] payloads, int[] probeFields, byte[][] services,
        byte[][] candidateHosts, int[] candidatePorts, byte[] destination, boolean deduplicate, Listener listener);
    public static native long discoverScheduled(byte[] name, long index, byte[] localIp, long handle,
        byte[][] probeHosts, byte[][] payloads, int[] probeFields, byte[][] services,
        byte[][] candidateHosts, int[] candidatePorts, byte[] destination, boolean deduplicate,
        boolean stopUdp, boolean deferMatch, Listener listener);
    public static native long discoverWithAccess(byte[] name, long index, byte[] localIp, long handle,
        byte[][] probeHosts, byte[][] payloads, int[] probeFields, byte[][] services,
        byte[][] candidateHosts, int[] candidatePorts, byte[] destination, boolean deduplicate,
        boolean stopUdp, boolean deferMatch, boolean interactive, Listener listener);
    public static native void acceptUdp(long token);
    public static native void interfaces(Listener listener);
    public static native void scan(long timeout, Listener listener);
    public static native void current(Listener listener);
    public static long connect(byte[] ssid, boolean prefix, byte[] passphrase, int security,
        boolean persistent, long timeout, Listener listener) {
        return connect(ssid, prefix, passphrase, security, persistent, timeout, 0, listener);
    }
    public static native long connect(byte[] ssid, boolean prefix, byte[] passphrase, int security,
        boolean persistent, long timeout, long cancellation, Listener listener);
    public static native long newCancellation();
    public static native void cancel(long cancellation);
    public static native void freeCancellation(long cancellation);
    public static native void closeSession(long session);
    public static native long watchState(long session);
    public static native int nextState(long watch);
    public static native void cancelState(long watch);
    public static native void freeState(long watch);
    public static native long processAcquire(byte[] name, long index, byte[] localIp, long handle);
    public static native long processAcquireWifi(byte[] ssid, boolean prefix, byte[] passphrase, int security,
        boolean persistent, long timeout, boolean interactive);
    public static native void processRelease(long lease);
    public static native void processFree(long lease);
}
