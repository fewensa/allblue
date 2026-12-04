package io.allblue.jni;

public final class HidNative {
    static { NativeLibraryLoader.load("allblue-hid"); }
    private HidNative() {}

    public static native DeviceRecord[] devices();
    public static native boolean isDiscovering();
    public static native long watchDiscoveryState();
    public static native int nextDiscoveryState(long watcher);
    public static native void stopDiscoveryState(long watcher);
    public static native void freeDiscoveryState(long watcher);
    public static native void discoveryStatus(long token);
    public static native long discover(Events events);
    public static native void stop(long subscription);
    public static native long open(byte[] path);
    public static native long openControl(long attempts, long delayMs, long timeoutMs);
    public static native void cancelOpen(long control);
    public static native void freeOpen(long control);
    public static native long openControlled(byte[] path, long control);
    public static native long openAndroidFd(int descriptor, int interfaceNumber, long control);
    public static native int duplicateOpenFd(int descriptor);
    public static native void releaseOpenFd(int descriptor);
    public static native long loopback();
    public static native long prepareOutput(long device);
    public static native byte[] outputReport(long ticket, int id, byte[] data, Events submitted, long[] fields);
    public static native void freeOutput(long ticket);
    public static native void cancelWrites(long device);
    public static native int write(long device, int id, byte[] data, boolean feature);
    public static native byte[] read(long device, int capacity, long timeout, int featureId);
    public static native void clearReadBuffer(long device);
    public static native long watch(long device, Events events);
    public static native void unwatch(long device, long subscription);
    public static native void close(long device);
    public static native void free(long device);
}
