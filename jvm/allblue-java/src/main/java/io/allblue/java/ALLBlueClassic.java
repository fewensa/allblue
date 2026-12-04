package io.allblue.java;

import io.allblue.core.ALLBlueDevice;
import io.allblue.jni.CoreNative;
import io.allblue.jni.DeviceRecord;
import java.time.Duration;

public final class ALLBlueClassic {
    private ALLBlueClassic() {}

    public static void showAccessoryPicker() { showAccessoryPicker(Duration.ofSeconds(60)); }
    public static void showAccessoryPicker(Duration timeout) {
        long ms = Desktop.millis(timeout);
        Desktop.call(() -> { CoreNative.showAccessoryPicker(ms); return null; });
    }

    /** Register before reading the initial Classic devices snapshot. */
    public static AccessoryWatcher watchAccessories() {
        return new AccessoryWatcher(Desktop.call(CoreNative::watchAccessories));
    }

    public static final class AccessoryEvent {
        public final boolean attached;
        public final ALLBlueDevice device;
        private AccessoryEvent(boolean attached, ALLBlueDevice device) {
            this.attached = attached;
            this.device = device;
        }
    }

    public static final class AccessoryWatcher implements AutoCloseable {
        private long handle;
        private int readers;
        private boolean closed;
        private AccessoryWatcher(long handle) { this.handle = handle; }

        /** Wait for a change, or poll with wait=false. Returns null when empty or closed. */
        public AccessoryEvent next(boolean wait) {
            final long current;
            synchronized (this) {
                if (closed) return null;
                current = handle;
                readers++;
            }
            try {
                boolean[] attached = new boolean[1];
                DeviceRecord raw = Desktop.call(() -> CoreNative.accessoryNext(current, wait, attached));
                return raw == null ? null : new AccessoryEvent(attached[0], Desktop.device(raw));
            } finally {
                synchronized (this) {
                    readers--;
                    releaseIfIdle();
                }
            }
        }

        /** Stop wakes in-flight readers. The last reader releases the observer. */
        @Override public synchronized void close() {
            if (closed) return;
            closed = true;
            CoreNative.accessoryStop(handle);
            releaseIfIdle();
        }

        private void releaseIfIdle() {
            if (closed && readers == 0 && handle != 0) {
                CoreNative.accessoryFree(handle);
                handle = 0;
            }
        }
    }
}
