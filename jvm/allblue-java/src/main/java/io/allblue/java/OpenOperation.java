package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import io.allblue.core.endpoint.Endpoint;
import io.allblue.jni.CoreNative;
import java.time.Duration;
import java.util.concurrent.CompletableFuture;

/** Owns the native deadline from submission until open returns. */
final class OpenOperation implements AutoCloseable {
    private long control;

    OpenOperation(OpenRetry retry) {
        control = Desktop.call(() -> CoreNative.openControl(retry == null ? 0 : retry.maxAttempts(),
                retry == null ? 0 : milliseconds(retry.delay()), retry == null ? 0 : milliseconds(retry.timeout())));
    }

    private static long milliseconds(Duration duration) {
        return (duration.toNanos() + 999_999L) / 1_000_000L;
    }

    synchronized void cancel() {
        if (control != 0) CoreNative.cancelOpen(control);
    }

    @Override public synchronized void close() {
        if (control != 0) {
            CoreNative.freeOpen(control);
            control = 0;
        }
    }

    ALLBlueChannel open(Endpoint endpoint, boolean interactive) {
        long token = Desktop.call(() -> Desktop.open(endpoint, control, interactive));
        return endpoint instanceof BleEndpoint ? new NativeBleChannel(token) : new NativeChannel(token, endpoint instanceof io.allblue.core.endpoint.TcpEndpoint);
    }

    static ALLBlueChannel run(Endpoint endpoint, boolean interactive, OpenRetry retry) {
        try (OpenOperation operation = new OpenOperation(retry)) {
            return operation.open(endpoint, interactive);
        }
    }

    static CompletableFuture<ALLBlueChannel> submit(Endpoint endpoint, boolean interactive, OpenRetry retry) {
        OpenOperation operation = new OpenOperation(retry);
        CompletableFuture<ALLBlueChannel> result = new CompletableFuture<ALLBlueChannel>() {
            @Override public boolean cancel(boolean interrupt) {
                boolean cancelled = super.cancel(interrupt);
                if (cancelled) operation.cancel();
                return cancelled;
            }
        };
        try {
            Desktop.IO.execute(() -> {
                try {
                    if (result.isDone()) return;
                    ALLBlueChannel channel = operation.open(endpoint, interactive);
                    if (!result.complete(channel)) channel.close();
                } catch (Throwable failure) {
                    result.completeExceptionally(failure);
                } finally {
                    operation.close();
                }
            });
        } catch (RuntimeException error) {
            operation.close();
            throw error;
        }
        return result;
    }
}
