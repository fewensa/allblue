package io.allblue.jni;

public final class HidNative {
    static { NativeLibraryLoader.load("allblue-hid"); }
    private HidNative() {}

    public static native DeviceRecord[] devices();
    public static native long discover(Events events);
    public static native void stop(long subscription);
    public static native long open(byte[] path);
    public static native long loopback();
    public static native int write(long device, int id, byte[] data, boolean feature);
    public static native byte[] read(long device, int capacity, long timeout, int featureId);
    public static native void clearReadBuffer(long device);
    public static native long watch(long device, Events events);
    public static native void unwatch(long device, long subscription);
    public static native void close(long device);
    public static native void free(long device);
}
