package io.allblue.hid;

import io.allblue.jni.HidNative;
import java.time.Duration;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.LongUnaryOperator;

final class HidOpenOperation implements AutoCloseable {
    private long control;

    HidOpenOperation(HidOpenRetry retry) {
        control = ALLBlueHidDevice.call(() -> HidNative.openControl(retry == null ? 0 : retry.maxAttempts(),
                retry == null ? 0 : milliseconds(retry.delay()), retry == null ? 0 : milliseconds(retry.timeout())));
    }

    private static long milliseconds(Duration value) { return (value.toNanos() + 999_999L) / 1_000_000L; }

    synchronized long handle() { return control; }

    synchronized void cancel() {
        if (control != 0) HidNative.cancelOpen(control);
    }

    @Override public synchronized void close() {
        if (control != 0) {
            HidNative.freeOpen(control);
            control = 0;
        }
    }

    static CompletableFuture<ALLBlueHidDevice> submit(HidOpenRetry retry, Executor executor,
            LongUnaryOperator open, Runnable releaseArgs) {
        final HidOpenOperation operation;
        try {
            Objects.requireNonNull(executor);
            operation = new HidOpenOperation(retry);
        } catch (RuntimeException | Error failure) {
            releaseArgs.run();
            throw failure;
        }
        AtomicBoolean admitted = new AtomicBoolean();
        Runnable release = () -> {
            try { operation.close(); }
            finally { releaseArgs.run(); }
        };
        CompletableFuture<ALLBlueHidDevice> result = new CompletableFuture<ALLBlueHidDevice>() {
            @Override public boolean cancel(boolean interrupt) {
                if (!super.cancel(interrupt)) return false;
                if (admitted.compareAndSet(false, true)) release.run();
                else operation.cancel();
                return true;
            }
        };
        try {
            executor.execute(() -> {
                if (!admitted.compareAndSet(false, true)) return;
                try {
                    if (result.isDone()) return;
                    long handle = ALLBlueHidDevice.call(() -> open.applyAsLong(operation.handle()));
                    ALLBlueHidDevice device = new ALLBlueHidDevice(handle);
                    if (!result.complete(device)) device.close();
                } catch (Throwable failure) {
                    result.completeExceptionally(failure);
                } finally {
                    release.run();
                }
            });
        } catch (RuntimeException | Error failure) {
            if (admitted.compareAndSet(false, true)) release.run();
            throw failure;
        }
        return result;
    }
}
