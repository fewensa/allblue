package io.allblue.java;

import io.allblue.core.ALLBlueChannel;

/** Package-private test bridge exposing real native loopback channels to :allblue-android tests. */
public final class TestAndroidLoopback {
    private TestAndroidLoopback() {}

    public static ALLBlueChannel open() {
        return NativeChannel.loopback();
    }

    public static void pushFlow(ALLBlueChannel channel, byte[] packet) {
        ((NativeChannel) channel).pushFlow(packet);
    }
}
