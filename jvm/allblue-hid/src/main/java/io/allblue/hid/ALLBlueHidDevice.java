package io.allblue.hid;

import io.allblue.jni.*;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.*;
import java.util.function.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;

public final class ALLBlueHidDevice implements AutoCloseable {
    private final NativeResource handle;

    ALLBlueHidDevice(long token) {
        handle = new NativeResource(token, HidNative::close, HidNative::free,
                e -> new HidException(e.code, e.getMessage()));
    }

    static <T> T call(Supplier<T> operation) {
        try { return operation.get(); }
        catch (NativeFailure e) { throw new HidException(e.code, e.getMessage()); }
    }

    private static ALLBlueHidInfo info(DeviceRecord record) {
        String[] t = record.text;
        int[] n = record.numbers;
        return new ALLBlueHidInfo(t[0], t[1], t[2], t[3], t[4], n[0], n[1], n[2], n[3],
                n[4], n[5], n[6], n[7], n[8]);
    }

    public static List<ALLBlueHidInfo> devices() { return devices(null); }
    public static List<ALLBlueHidInfo> devices(Predicate<ALLBlueHidInfo> filter) {
        List<ALLBlueHidInfo> result = new ArrayList<>();
        for (DeviceRecord record : call(HidNative::devices)) {
            ALLBlueHidInfo device = info(record);
            if (filter == null || filter.test(device)) result.add(device);
        }
        return Collections.unmodifiableList(result);
    }

    public static boolean isDiscovering() { return call(HidNative::isDiscovering); }

    public static HidSubscription watchDiscoveryState(Consumer<Boolean> listener) {
        return watchDiscoveryState(listener, error -> {
            Thread thread = Thread.currentThread();
            thread.getUncaughtExceptionHandler().uncaughtException(thread, error);
        });
    }

    public static HidSubscription watchDiscoveryState(Consumer<Boolean> listener, Consumer<Throwable> onError) {
        Objects.requireNonNull(listener);
        Objects.requireNonNull(onError);
        return new HidDiscoveryState(call(HidNative::watchDiscoveryState), listener, onError);
    }

    public static HidSubscription discover(Consumer<ALLBlueHidInfo> listener) {
        return discover(null, listener);
    }
    public static HidSubscription discover(Predicate<ALLBlueHidInfo> filter, Consumer<ALLBlueHidInfo> listener) {
        Objects.requireNonNull(listener);
        Delivery<ALLBlueHidInfo> delivery = new Delivery<>(device -> {
            if (filter == null || filter.test(device)) listener.accept(device);
        });
        long token = call(() -> HidNative.discover(new Events() {
            @Override public void device(DeviceRecord record) { delivery.offer(info(record)); }
        }));
        return new HidSubscription() {
            private long handle = token;
            private synchronized void stop() {
                if (handle != 0) {
                    HidNative.stop(handle);
                    handle = 0;
                }
            }
            private final Runnable cancel = delivery.subscription(this::stop);
            @Override public void cancel() { cancel.run(); }
            @Override public synchronized void checkStatus() {
                if (handle != 0) call(() -> { HidNative.discoveryStatus(handle); return null; });
            }
        };
    }

    public static ALLBlueHidDevice open(ALLBlueHidInfo info) { return open(info.id()); }
    public static ALLBlueHidDevice open(String idOrPath) {
        return new ALLBlueHidDevice(call(() -> HidNative.open(idOrPath.getBytes(StandardCharsets.UTF_8))));
    }
    public static ALLBlueHidDevice open(ALLBlueHidInfo info, HidOpenRetry retry) {
        return open(selectedId(info), retry);
    }

    /** Opens the selected collection using one deadline for all attempts. */
    public static ALLBlueHidDevice open(String idOrPath, HidOpenRetry retry) {
        if (retry == null) return open(idOrPath);
        try (HidOpenOperation operation = new HidOpenOperation(retry)) {
            return new ALLBlueHidDevice(call(() -> HidNative.openControlled(
                    idOrPath.getBytes(StandardCharsets.UTF_8), operation.handle())));
        }
    }

    public static CompletableFuture<ALLBlueHidDevice> openAsync(
            ALLBlueHidInfo info, HidOpenRetry retry, Executor executor) {
        return openAsync(selectedId(info), retry, executor);
    }

    public static CompletableFuture<ALLBlueHidDevice> openAsync(
            String idOrPath, HidOpenRetry retry, Executor executor) {
        byte[] key = idOrPath.getBytes(StandardCharsets.UTF_8);
        return HidOpenOperation.submit(retry, executor, control -> HidNative.openControlled(key, control), () -> {});
    }

    /** The caller keeps the original descriptor and closes it after this call returns. */
    public static ALLBlueHidDevice openAndroidFd(int descriptor, int interfaceNumber, HidOpenRetry retry) {
        if (retry == null)
            return new ALLBlueHidDevice(call(() -> HidNative.openAndroidFd(descriptor, interfaceNumber, 0)));
        try (HidOpenOperation operation = new HidOpenOperation(retry)) {
            return new ALLBlueHidDevice(call(() -> HidNative.openAndroidFd(descriptor, interfaceNumber, operation.handle())));
        }
    }

    /** Acquires an owned descriptor duplicate before handing the open to the executor. */
    public static CompletableFuture<ALLBlueHidDevice> openAndroidFdAsync(
            int descriptor, int interfaceNumber, HidOpenRetry retry, Executor executor) {
        Objects.requireNonNull(executor);
        int owned = call(() -> HidNative.duplicateOpenFd(descriptor));
        return HidOpenOperation.submit(retry, executor, control -> HidNative.openAndroidFd(owned, interfaceNumber, control),
                () -> HidNative.releaseOpenFd(owned));
    }

    private static String selectedId(ALLBlueHidInfo info) {
        String id = info.id();
        return id == null || id.isEmpty() ? info.path() : id;
    }

    static ALLBlueHidDevice loopback() { return new ALLBlueHidDevice(HidNative.loopback()); }

    public int writeOutputReport(byte id, byte[] payload) {
        return handle.use(h -> HidNative.write(h, Byte.toUnsignedInt(id), payload, false));
    }
    private NativeResource prepareOutput(boolean requireReports) {
        return handle.inspect(h -> {
            long token = HidNative.prepareOutput(h);
            if (token == 0 && requireReports) throw new HidException(-7, "Native runtime lacks HID output progress");
            return token == 0 ? null : new NativeResource(token, ignored -> {}, HidNative::freeOutput,
                    e -> new HidException(e.code, e.getMessage()));
        }, () -> null);
    }

    private static HidWriteReport report(long token, byte id, byte[] payload, Runnable onSubmitted) {
        long[] fields = new long[7];
        class Submitted extends Events {
            volatile CompletableFuture<Void> delivery;
            @Override public void complete() { delivery = CompletableFuture.runAsync(onSubmitted); }
        }
        Submitted callback = onSubmitted == null ? null : new Submitted();
        byte[] diagnostic = HidNative.outputReport(token, Byte.toUnsignedInt(id), payload, callback, fields);
        if (callback != null && callback.delivery != null) callback.delivery.join();
        return HidWriteReport.fromNative(fields, diagnostic);
    }

    public HidWriteReport writeReport(byte id, byte[] payload) {
        return writeReport(id, payload, null);
    }

    public HidWriteReport writeReport(byte id, byte[] payload, Runnable onSubmitted) {
        Objects.requireNonNull(payload);
        try (NativeResource ticket = prepareOutput(true)) {
            return ticket == null ? HidWriteReport.disconnected(payload.length)
                    : ticket.use(t -> report(t, id, payload, onSubmitted));
        }
    }

    public CompletableFuture<HidWriteReport> writeReportAsync(byte id, byte[] payload, Runnable onSubmitted,
                                                              Executor executor) {
        Objects.requireNonNull(payload);
        Objects.requireNonNull(executor);
        NativeResource ticket = prepareOutput(true);
        return ticket == null ? CompletableFuture.completedFuture(HidWriteReport.disconnected(payload.length))
                : ticket.submitAndClose(executor, t -> report(t, id, payload, onSubmitted));
    }

    /** Admits the output report before handing work to the executor. */
    public CompletableFuture<Integer> writeOutputReportAsync(byte id, byte[] payload, Executor executor) {
        Objects.requireNonNull(payload);
        Objects.requireNonNull(executor);
        NativeResource ticket = prepareOutput(false);
        if (ticket == null) return CompletableFuture.supplyAsync(() -> writeOutputReport(id, payload), executor);
        return ticket.submitAndClose(executor, t -> {
            HidWriteReport result = report(t, id, payload, null);
            if (result.error() != null) throw result.error();
            return Math.toIntExact(result.confirmedBytes());
        });
    }

    public void cancelWrites() {
        handle.inspect(h -> { HidNative.cancelWrites(h); return null; }, () -> null);
    }

    public void sendFeatureReport(byte id, byte[] payload) {
        handle.use(h -> HidNative.write(h, Byte.toUnsignedInt(id), payload, true));
    }
    public byte[] getFeatureReport(byte id, int capacity) {
        return handle.use(h -> HidNative.read(h, capacity, 0, Byte.toUnsignedInt(id)));
    }
    public void clearReadBuffer() {
        handle.use(h -> { HidNative.clearReadBuffer(h); return null; });
    }
    public HidInputReport readInputReport(int capacity, Duration timeout) {
        if (timeout.isNegative()) throw new IllegalArgumentException("Negative timeout");
        byte[] report = handle.use(h -> HidNative.read(h, capacity, timeout.toMillis(), -1));
        return new HidInputReport(Byte.toUnsignedInt(report[0]), Arrays.copyOfRange(report, 1, report.length));
    }

    private static Events reports(Delivery<HidInputReport> delivery) {
        return new Events() {
            @Override public void packet(int id, byte[] data) { delivery.offer(new HidInputReport(id, data)); }
        };
    }
    public HidSubscription watchInputReports(Consumer<HidInputReport> listener) {
        Delivery<HidInputReport> delivery = new Delivery<>(listener);
        Events events = reports(delivery);
        return handle.watch(h -> HidNative.watch(h, events), HidNative::unwatch, delivery)::run;
    }
    @Override public void close() { handle.close(); }
}
