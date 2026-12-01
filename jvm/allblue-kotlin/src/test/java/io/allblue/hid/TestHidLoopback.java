package io.allblue.hid;

/** Package-private test bridge exposing ALLBlueHidDevice loopback to :allblue-kotlin tests. */
public final class TestHidLoopback {
    private TestHidLoopback() {}

    public static ALLBlueHidDevice open() {
        return ALLBlueHidDevice.loopback();
    }
}
