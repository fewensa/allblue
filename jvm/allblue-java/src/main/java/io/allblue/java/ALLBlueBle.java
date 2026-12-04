package io.allblue.java;

import io.allblue.core.*;
import io.allblue.jni.BleNative;
import java.util.function.Consumer;

public final class ALLBlueBle {
    private ALLBlueBle() {}
    public static BleAdapterState adapterState() {
        return Desktop.call(() -> BleAdapterState.values()[BleNative.adapterState()]);
    }
    public static WatchSubscription watchAdapterState(Consumer<BleAdapterState> listener, Consumer<Throwable> error) {
        return BleObservation.start(BleNative::watchAdapter,
                h -> BleAdapterState.values()[BleNative.nextAdapter(h)], listener, error);
    }
    public static WatchSubscription watchAdapterState(Consumer<BleAdapterState> listener) {
        return watchAdapterState(listener, error -> { throw new RuntimeException(error); });
    }
}
