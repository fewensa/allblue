package io.allblue.jni;

/** Private SDK-to-driver JNI protocol. One adapter is retained for each attachment. */
public final class CustomNative {
    static { CoreNative.initialize(); }
    private CustomNative() {}
    public interface Adapter {
        int attach(long sink);
        void detach(long sink);
        int maxPacketSize();
        boolean ready();
        int write(byte[] packet, long request, int[] progress);
        int close();
        int readGatt(String characteristic, String service, long timeoutMs, byte[] output);
        int profile(String[] uuids, int[] options);
        int limits(int peerLimit, int[] output);
    }
    public static native long open(Adapter adapter, int ownership, int framing, int confirmation, boolean observes,
                                   boolean hasGatt, boolean observesMtu);
    public static native void receive(long sink, byte[] packet, boolean flow);
    public static native void freeSink(long sink);
    public static native void ready(long sink);
    public static native void disconnect(long sink, int reason);
    public static native boolean cancelled(long request);
    public static native void submitted(long request);
}
