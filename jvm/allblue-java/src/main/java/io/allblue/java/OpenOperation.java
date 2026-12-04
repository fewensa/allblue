package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import io.allblue.core.endpoint.Endpoint;
import io.allblue.core.endpoint.CustomEndpoint;
import io.allblue.core.endpoint.TcpEndpoint;
import io.allblue.jni.CoreNative;
import java.time.Duration;
import java.util.concurrent.*;

/** Owns the native deadline from submission until open returns. */
final class OpenOperation implements AutoCloseable {
    private static final ScheduledThreadPoolExecutor DEADLINES = new ScheduledThreadPoolExecutor(1, job -> {
        Thread thread = new Thread(job, "allblue-custom-open-deadline");
        thread.setDaemon(true);
        return thread;
    });
    static { DEADLINES.setRemoveOnCancelPolicy(true); }
    private long control;

    OpenOperation(OpenRetry retry) {
        control = Desktop.call(() -> CoreNative.openControl(retry == null ? 0 : retry.maxAttempts(),
                retry == null ? 0 : milliseconds(retry.delay()), retry == null ? 0 : milliseconds(retry.timeout())));
    }

    private static long milliseconds(Duration duration) {
        return (duration.toNanos() + 999_999L) / 1_000_000L;
    }

    synchronized long handle() { return control; }

    synchronized void cancel() {
        if (control != 0) CoreNative.cancelOpen(control);
    }

    @Override public synchronized void close() {
        if (control != 0) {
            CoreNative.freeOpen(control);
            control = 0;
        }
    }

    private long remaining() {
        return Desktop.call(() -> CoreNative.openRemaining(control));
    }

    ALLBlueChannel open(Endpoint endpoint, boolean interactive) {
        if (endpoint instanceof CustomEndpoint) {
            remaining();
            // The endpoint carries a concrete driver. An accepted attach can consume its ownership.
            ALLBlueChannel channel = Desktop.call(() -> CustomChannels.open((CustomEndpoint) endpoint));
            try {
                remaining();
                return channel;
            } catch (RuntimeException error) {
                channel.close();
                throw error;
            }
        }
        long token = Desktop.call(() -> Desktop.open(endpoint, control, interactive));
        return endpoint instanceof BleEndpoint ? new NativeBleChannel(token) : new NativeChannel(token, endpoint instanceof TcpEndpoint);
    }

    static ALLBlueChannel run(Endpoint endpoint, boolean interactive, OpenRetry retry) {
        if (endpoint instanceof CustomEndpoint && retry != null) {
            try { return submit(endpoint, interactive, retry).join(); }
            catch (CompletionException error) {
                if (error.getCause() instanceof RuntimeException) throw (RuntimeException)error.getCause();
                if (error.getCause() instanceof Error) throw (Error)error.getCause();
                throw error;
            }
        }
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
            if (endpoint instanceof CustomEndpoint && retry != null) {
                ScheduledFuture<?> timer = DEADLINES.schedule(() ->
                    result.completeExceptionally(new ALLBlueException.Timeout("Custom driver attach timed out")),
                    operation.remaining(), TimeUnit.MILLISECONDS);
                result.whenComplete((channel, failure) -> timer.cancel(false));
            }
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
