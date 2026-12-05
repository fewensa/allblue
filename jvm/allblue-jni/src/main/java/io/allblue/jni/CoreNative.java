package io.allblue.jni;

import java.nio.ByteBuffer;

public final class CoreNative {
    static { NativeLibraryLoader.load("allblue"); }
    private CoreNative() {}
    static void initialize() { /* Class initialization binds the core library once. */ }

    public static native long open(int transport, byte[][] text, int[] options, Events flow,
                                   int credits, int mtu);
    public static native long classicPairing(byte[][] text, int[] options, long dialog);
    public static native long pairingCreate(long timeoutMs);
    public static native PairingRecord pairingTake(long dialog);
    public static native void pairingReply(long dialog, long ticket, int decision, byte[] pin);
    public static native void pairingCancel(long dialog);
    public static native void pairingFree(long dialog);
    public static native long openControlled(int transport, byte[][] text, int[] options, Events flow,
                                   int credits, int mtu, long control, boolean interactive);
    public static native int supportedTransports();
    public static native long localNetworkAccess(long control, boolean interactive);
    public static native long discoveryAccess(int transport, long control, boolean interactive);
    public static native long endpointAccess(int transport, byte[][] text, int[] options,
                                              long control, boolean interactive, int operation);
    public static native AccessRecord consumeAccess(long result, int expectedKind);
    public static native long openControl(long attempts, long delayMs, long timeoutMs);
    public static native long openRemaining(long control);
    public static native void cancelOpen(long control);
    public static native void freeOpen(long control);
    public static native long loopback();
    public static native void pushFlow(long channel, byte[] packet);
    public static native void showAccessoryPicker(long timeoutMs);
    public static native long watchAccessories();
    public static native DeviceRecord accessoryNext(long handle, boolean wait, boolean[] attached);
    public static native void accessoryStop(long handle);
    public static native void accessoryFree(long handle);
    public static native long usbWatchHotplug();
    public static native DeviceRecord usbHotplugNext(long handle, int timeout, int[] kind);
    public static native void usbHotplugClose(long handle);
    public static native DeviceRecord[] devices(int transport);
    public static native boolean isDiscovering(int transport);
    public static native long watchDiscoveryState(int transport);
    public static native int nextDiscoveryState(long watcher);
    public static native void closeDiscoveryState(long watcher);
    public static native long openDiscovery(int transport);
    public static native long openInteractiveDiscovery(int transport, long control);
    public static native DeviceRecord nextDevice(long watcher);
    public static native void closeDiscovery(long watcher);
    public static native long discover(int transport, Events events);
    public static native void stop(long subscription);
    public static native int transfer(long channel, int operation, byte[] array, ByteBuffer direct,
                                      int offset, int length, long timeout, int mode);
    public static native void writeCharacteristic(long channel, byte[] data, byte[] uuid, int response, int mode);
    public static native boolean supportsTargetedReports();
    public static native byte[] targetedWriteProgress(long channel, long ticket, byte[] payload, byte[] uuid,
                                                      int response, int mode, Events submitted, long[] fields);
    public static native long prepareWrite(long channel);
    public static native void freePrepared(long ticket);
    public static native byte[] writeProgress(long channel, long ticket, byte[] payload, ByteBuffer direct,
                                             int offset, int length, int mode, Events submitted, long[] result);
    public static byte[] writeReport(long channel, byte[] payload, int mode, Events submitted, long[] result) {
        return writeProgress(channel, 0, payload, null, 0, payload.length, mode, submitted, result);
    }
    public static native void cancelWrites(long channel);
    public static native void checkTerminalError(long channel);
    public static native long discoverClassic(boolean includeCached, Events events);
    public static native int disconnectKind(long channel);
    public static native void checkDisconnectDiagnostic(long channel);
    public static native int state(long channel);
    public static native int maxPacketSize(long channel);
    public static native void clear(long channel);
    public static native long watch(long channel, Events events, boolean state);
    public static native long watchPackets(long channel, Events events);
    public static native void unwatch(long channel, long subscription);
    public static native void flow(long channel, Events events, int credits, int mtu);
    public static native void close(long channel);
    public static native void free(long channel);
}
