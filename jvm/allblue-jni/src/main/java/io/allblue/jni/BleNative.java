package io.allblue.jni;

/** JNI for the versioned BLE endpoint and connection capabilities. */
public final class BleNative {
    static { CoreNative.initialize(); }
    private BleNative() {}
    public static native long open(byte[][] text, int[] options, Events parser, int credits, int mtu,
                                   byte[][] selectors, int[] kinds);
    public static native long openControlled(byte[][] text, int[] options, Events parser, int credits, int mtu,
                                   byte[][] selectors, int[] kinds, long control, boolean interactive);
    public static native long endpointOperation(byte[][] text, int[] options, Events parser, int credits, int mtu,
                                   byte[][] selectors, int[] kinds, long control, boolean interactive, int operation);
    public static native byte[] readCharacteristic(long handle, byte[] service, byte[] characteristic, long timeout);
    public static native int[] mtu(long handle);
    public static native String[] profile(long handle, int[] options);
    public static native int adapterState();
    public static native long watchAdapter();
    public static native long watchMtu(long handle);
    public static native int nextAdapter(long observer);
    public static native int[] nextMtu(long observer);
    public static native void cancel(long observer);
    public static native void free(long observer);
}
