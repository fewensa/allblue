package io.allblue.hid;

import io.allblue.jni.*;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.*;
import java.util.function.*;

public final class ALLBlueHidDevice implements AutoCloseable {
    private final NativeResource handle;

    private ALLBlueHidDevice(long token) {
        handle = new NativeResource(token, HidNative::close, HidNative::free,
                e -> new HidException(e.code, e.getMessage()));
    }

    private static <T> T call(Supplier<T> operation) {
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
    static ALLBlueHidDevice loopback() { return new ALLBlueHidDevice(HidNative.loopback()); }

    public int writeOutputReport(byte id, byte[] payload) {
        return handle.use(h -> HidNative.write(h, Byte.toUnsignedInt(id), payload, false));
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
