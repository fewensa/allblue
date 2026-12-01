package io.allblue.jni;

import java.nio.charset.StandardCharsets;

public final class NativeFailure extends RuntimeException {
    public final int code;
    private NativeFailure(int code, byte[] message) {
        super(new String(message, StandardCharsets.UTF_8));
        this.code = code;
    }
}
