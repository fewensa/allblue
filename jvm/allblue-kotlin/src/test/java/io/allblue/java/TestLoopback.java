package io.allblue.java;

import io.allblue.core.ALLBlueChannel;

/** Package-private test bridge exposing NativeChannel loopback to :allblue-kotlin tests. */
public final class TestLoopback {
    private TestLoopback() {}

    public static ALLBlueChannel open() {
        return NativeChannel.loopback();
    }

    public static void pushFlow(ALLBlueChannel channel, byte[] packet) {
        ((NativeChannel) channel).pushFlow(packet);
    }
}
