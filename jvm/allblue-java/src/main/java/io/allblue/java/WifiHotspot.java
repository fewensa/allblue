package io.allblue.java;

import io.allblue.core.*;
import io.allblue.jni.*;
import java.time.Duration;
import java.util.*;

public final class WifiHotspot {
    private WifiHotspot() {}

    public static List<WifiAccessPoint> scanAccessPoints(Duration timeout) {
        return Desktop.call(() -> {
            List<WifiAccessPoint> points = new ArrayList<>();
            NetNative.scan(Desktop.millis(timeout), (names, nums, data, keys, values) ->
                    points.add(new WifiAccessPoint(Net.text(names[0]), WifiSecurity.values()[(int)nums[0]])));
            return Collections.unmodifiableList(points);
        });
    }

    private static WifiHotspotInfo info(byte[][] names, long[] nums) {
        return new WifiHotspotInfo(Net.text(names[0]), (int)nums[0], Net.text(names[1]),
                new NetworkBinding(Net.text(names[2]), nums[1], Net.text(names[3]), nums[2]));
    }

    public static Optional<WifiHotspotInfo> currentNetwork() {
        WifiHotspotInfo[] result = new WifiHotspotInfo[1];
        return Desktop.call(() -> {
            NetNative.current((names, nums, data, keys, values) -> result[0] = info(names, nums));
            return Optional.ofNullable(result[0]);
        });
    }

    public static WifiHotspotSession connect(WifiHotspotConfig config) {
        WifiHotspotInfo[] info = new WifiHotspotInfo[1];
        long token = Desktop.call(() -> NetNative.connect(Net.utf8(config.ssid()), config.match() == SsidMatch.PREFIX,
                Net.utf8(config.passphrase()), config.security().ordinal(), !config.joinOnce(), Desktop.millis(config.timeout()),
                (names, nums, data, keys, values) -> info[0] = info(names, nums)));
        NativeResource resource = new NativeResource(token, NetNative::closeSession, ignored -> {},
                e -> ALLBlueException.fromStatus(e.code, e.getMessage()));
        return new WifiHotspotSession() {
            public WifiHotspotInfo info() { return info[0]; }
            public void close() { resource.close(); }
        };
    }
}
