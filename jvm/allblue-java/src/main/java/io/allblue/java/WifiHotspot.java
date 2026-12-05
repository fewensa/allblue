package io.allblue.java;

import io.allblue.core.*;
import io.allblue.jni.*;
import java.time.Duration;
import java.util.*;
import java.util.function.Consumer;

public final class WifiHotspot {
    private WifiHotspot() {}

    public static List<WifiAccessPoint> scanAccessPoints(Duration timeout) {
        return Desktop.call(() -> {
            List<WifiAccessPoint> points = new ArrayList<>();
            NetNative.scan(Desktop.millis(timeout), (names, nums, data, keys, values) ->
                    points.add(new WifiAccessPoint(Net.text(names[0]), WifiSecurity.values()[(int)nums[0]],
                            Net.text(names[1]), rssi(nums[1]), frequency(nums[2]), timestamp(nums[3]), WifiBand.values()[(int)nums[4]])));
            return Collections.unmodifiableList(points);
        });
    }

    private static Integer rssi(long value) { return value == Integer.MIN_VALUE ? null : (int)value; }
    private static Integer frequency(long value) { return value == 0 ? null : (int)value; }
    private static Long timestamp(long value) { return value == -1 ? null : value; }

    private static WifiHotspotInfo info(byte[][] names, long[] nums) {
        return new WifiHotspotInfo(Net.text(names[0]), (int)nums[0], Net.text(names[1]),
                new NetworkBinding(Net.text(names[2]), nums[1], Net.text(names[3]), nums[2]),
                Net.text(names[4]), rssi(nums[3]), frequency(nums[4]), timestamp(nums[5]), WifiBand.values()[(int)nums[6]]);
    }

    public static Optional<WifiHotspotInfo> currentNetwork() {
        WifiHotspotInfo[] result = new WifiHotspotInfo[1];
        return Desktop.call(() -> {
            NetNative.current((names, nums, data, keys, values) -> result[0] = info(names, nums));
            return Optional.ofNullable(result[0]);
        });
    }

    public static WifiHotspotSession connect(WifiHotspotConfig config) {
        return connect(config, 0);
    }

    /** One cancellation token may be signalled from another thread during connect. */
    public static final class Cancellation implements AutoCloseable {
        private volatile boolean cancelled;
        private final NativeResource nativeToken = new NativeResource(NetNative.newCancellation(),
                NetNative::cancel, NetNative::freeCancellation, e -> ALLBlueException.fromStatus(e.code, e.getMessage()));
        public void cancelConnect() {
            nativeToken.use(t -> { cancelled = true; NetNative.cancel(t); return null; });
        }
        public void close() { cancelled = true; nativeToken.close(); }
    }

    public static WifiHotspotSession connect(WifiHotspotConfig config, Cancellation cancellation) {
        try {
            return cancellation.nativeToken.use(t -> connect(config, t));
        } catch (ALLBlueException.Disconnected e) {
            // Older native libraries report a cancelled join as disconnected.
            if (cancellation.cancelled) throw new ALLBlueException.Cancelled(e.getMessage());
            throw e;
        }
    }

    private static WifiHotspotSession connect(WifiHotspotConfig config, long cancellation) {
        WifiHotspotInfo[] info = new WifiHotspotInfo[1];
        long token = Desktop.call(() -> NetNative.connect(Net.utf8(config.ssid()), config.match() == SsidMatch.PREFIX,
                Net.utf8(config.passphrase()), config.security().ordinal(), !config.joinOnce(), Desktop.millis(config.timeout()), cancellation,
                (names, nums, data, keys, values) -> info[0] = info(names, nums)));
        NativeResource resource = new NativeResource(token, NetNative::closeSession, ignored -> {},
                e -> ALLBlueException.fromStatus(e.code, e.getMessage()));
        return new WifiHotspotSession() {
            private boolean closed;
            public WifiHotspotInfo info() { return info[0]; }
            public synchronized WatchSubscription watchState(Consumer<WifiHotspotState> listener,
                    Runnable onComplete, Consumer<Throwable> onError) {
                Objects.requireNonNull(listener);
                Objects.requireNonNull(onComplete);
                Objects.requireNonNull(onError);
                if (closed) {
                    onComplete.run();
                    return () -> {};
                }
                long watch = resource.use(NetNative::watchState);
                NativeResource state = new NativeResource(watch, NetNative::cancelState, NetNative::freeState,
                        e -> ALLBlueException.fromStatus(e.code, e.getMessage()));
                return Discovery.start(() -> {
                    int value = state.inspect(NetNative::nextState, () -> -1);
                    if (value == -1) throw new ALLBlueException.Disconnected("Hotspot watch ended");
                    return value < 0 ? null : WifiHotspotState.values()[value];
                }, state::close, listener, onComplete, onError, state::close);
            }
            public synchronized void close() {
                if (closed) return;
                closed = true;
                resource.close();
            }
        };
    }
}
