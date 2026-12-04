package io.allblue.java;

import io.allblue.core.ALLBlueDevice;
import io.allblue.jni.CoreNative;
import java.time.Duration;

public final class UsbHotplugWatcher implements AutoCloseable {
    public enum Kind { ATTACHED, PERMISSION_GRANTED, DETACHED }
    public static final class Event {
        public final Kind kind;
        public final ALLBlueDevice device;
        Event(Kind kind, ALLBlueDevice device) { this.kind = kind; this.device = device; }
    }

    private long handle;
    private UsbHotplugWatcher(long handle) { this.handle = handle; }
    public static UsbHotplugWatcher watch() {
        return new UsbHotplugWatcher(Desktop.call(CoreNative::usbWatchHotplug));
    }

    /** Returns null if the timeout expires before the next event. */
    public synchronized Event next(Duration timeout) {
        if (handle == 0) throw new IllegalStateException("USB watcher closed");
        int ms = Math.toIntExact(timeout.toMillis());
        if (ms < 0) throw new IllegalArgumentException("Negative timeout");
        int[] kind = new int[1];
        return Desktop.call(() -> {
            io.allblue.jni.DeviceRecord row = CoreNative.usbHotplugNext(handle, ms, kind);
            return row == null ? null : new Event(Kind.values()[kind[0]-1], Desktop.device(row));
        });
    }

    @Override public synchronized void close() {
        if (handle != 0) CoreNative.usbHotplugClose(handle);
        handle = 0;
    }
}
