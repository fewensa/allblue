package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.CustomEndpoint;
import io.allblue.core.endpoint.Endpoint;
import io.allblue.core.endpoint.BleEndpoint;
import io.allblue.jni.*;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.function.*;

public final class ALLBlue {
    private ALLBlue() {}

    /** Concrete transports available in the loaded native library. */
    public static Set<Transport> supportedTransports() {
        int mask = Desktop.call(() -> {
            try { return CoreNative.supportedTransports(); }
            catch (UnsatisfiedLinkError legacyBridge) { return -1; }
        });
        if (mask < 0) return Collections.emptySet();
        Set<Transport> available = EnumSet.noneOf(Transport.class);
        for (Transport kind : Transport.values()) {
            if (kind != Transport.ALL && (mask & (1 << kind.code())) != 0) available.add(kind);
        }
        return Collections.unmodifiableSet(available);
    }

    public static boolean supportsTransport(Transport transport) {
        Set<Transport> available = supportedTransports();
        return transport == Transport.ALL ? !available.isEmpty() : available.contains(transport);
    }

    /** Reads host readiness without requesting permission or starting a chooser. */
    public static AccessResult accessStatus(AccessRequest request) {
        return AccessOperation.run(request, false, 0);
    }

    /** Requests host consent or device selection for a user action. */
    public static AccessResult requestAccess(AccessRequest request) {
        return AccessOperation.run(request, true, 0);
    }

    public static CompletableFuture<AccessResult> accessStatusAsync(AccessRequest request) {
        return AccessOperation.submit(request, false);
    }

    public static CompletableFuture<AccessResult> requestAccessAsync(AccessRequest request) {
        return AccessOperation.submit(request, true);
    }

    public static BleChannel open(BleEndpoint endpoint) {
        return Desktop.call(() -> new NativeBleChannel(Desktop.open(endpoint)));
    }
    public static ALLBlueChannel open(Endpoint endpoint) {
        if (endpoint instanceof CustomEndpoint)
            return Desktop.call(() -> CustomChannels.open((CustomEndpoint) endpoint));
        if (endpoint instanceof BleEndpoint) return open((BleEndpoint)endpoint);
        return Desktop.call(() -> new NativeChannel(Desktop.open(endpoint), endpoint instanceof io.allblue.core.endpoint.TcpEndpoint));
    }
    public static CompletableFuture<ALLBlueChannel> openAsync(Endpoint endpoint) {
        return CompletableFuture.supplyAsync(() -> open(endpoint), Desktop.IO);
    }
    public static ALLBlueChannel open(Endpoint endpoint, OpenRetry retry) {
        return open(endpoint, false, retry);
    }
    public static BleChannel open(BleEndpoint endpoint, OpenRetry retry) {
        return open(endpoint, false, retry);
    }
    public static BleChannel open(BleEndpoint endpoint, boolean interactive, OpenRetry retry) {
        return (BleChannel) open((Endpoint)endpoint, interactive, retry);
    }
    public static ALLBlueChannel open(Endpoint endpoint, boolean interactive, OpenRetry retry) {
        return OpenOperation.run(Objects.requireNonNull(endpoint), interactive, retry);
    }
    public static CompletableFuture<ALLBlueChannel> openAsync(Endpoint endpoint, OpenRetry retry) {
        return openAsync(endpoint, false, retry);
    }
    public static CompletableFuture<ALLBlueChannel> openAsync(Endpoint endpoint, boolean interactive, OpenRetry retry) {
        return OpenOperation.submit(Objects.requireNonNull(endpoint), interactive, retry);
    }
    public static List<ALLBlueDevice> devices() { return devices(Transport.ALL); }
    public static List<ALLBlueDevice> devices(Transport transport) { return devices(transport, null); }
    public static List<ALLBlueDevice> devices(Transport transport, Predicate<ALLBlueDevice> filter) {
        DeviceRecord[] records = Desktop.call(() -> CoreNative.devices(transport.code()));
        List<ALLBlueDevice> result = new ArrayList<>();
        for (DeviceRecord record : records) {
            ALLBlueDevice device = Desktop.device(record);
            if (filter == null || filter.test(device)) result.add(device);
        }
        return Collections.unmodifiableList(result);
    }
    public static CompletableFuture<List<ALLBlueDevice>> devicesAsync() { return devicesAsync(Transport.ALL); }
    public static CompletableFuture<List<ALLBlueDevice>> devicesAsync(Transport transport) {
        return devicesAsync(transport, null);
    }
    public static CompletableFuture<List<ALLBlueDevice>> devicesAsync(Transport transport, Predicate<ALLBlueDevice> filter) {
        return CompletableFuture.supplyAsync(() -> devices(transport, filter), Desktop.IO);
    }

    /** Returns the current SDK discovery activity without starting a scan. */
    public static boolean isDiscovering(Transport transport) {
        return Desktop.call(() -> CoreNative.isDiscovering(transport.code()));
    }

    /** Delivers the current activity followed by ordered changes until the subscription closes. */
    public static WatchSubscription watchDiscoveryState(Transport transport, Consumer<Boolean> listener) {
        return watchDiscoveryState(transport, listener, error -> {
            Thread thread = Thread.currentThread();
            thread.getUncaughtExceptionHandler().uncaughtException(thread, error);
        });
    }

    public static WatchSubscription watchDiscoveryState(Transport transport, Consumer<Boolean> listener,
            Consumer<Throwable> onError) {
        Objects.requireNonNull(listener);
        Objects.requireNonNull(onError);
        long handle = Desktop.call(() -> CoreNative.watchDiscoveryState(transport.code()));
        return Discovery.start(() -> {
            int state = Desktop.call(() -> CoreNative.nextDiscoveryState(handle));
            return state < 0 ? null : Boolean.valueOf(state != 0);
        }, () -> CoreNative.closeDiscoveryState(handle), listener, () -> {}, onError);
    }

    public static WatchSubscription discover(NetDiscoveryOptions options, Consumer<ALLBlueDevice> listener) {
        return Net.discover(options, listener);
    }

    public static WatchSubscription discover(NetDiscoveryOptions options, Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        return discover(options, false, filter, listener, onComplete, onError);
    }

    public static WatchSubscription discover(NetDiscoveryOptions options, boolean interactive, Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        try { return Net.discover(options, interactive, filter, listener, onComplete, onError); }
        catch (RuntimeException error) { onError.accept(error); return () -> {}; }
    }

    public static WatchSubscription discover(Consumer<ALLBlueDevice> listener) {
        return discover(Transport.ALL, null, listener);
    }
    public static WatchSubscription discover(Transport transport, Consumer<ALLBlueDevice> listener) {
        return discover(transport, null, listener);
    }
    public static WatchSubscription discover(Transport transport, Predicate<ALLBlueDevice> filter,
                                              Consumer<ALLBlueDevice> listener) {
        Objects.requireNonNull(listener);
        Delivery<ALLBlueDevice> delivery = new Delivery<>(device -> {
            if (filter == null || filter.test(device)) listener.accept(device);
        });
        long token = Desktop.call(() -> CoreNative.discover(transport.code(), new Events() {
            @Override public void device(DeviceRecord record) { delivery.offer(Desktop.device(record)); }
        }));
        return delivery.subscription(() -> CoreNative.stop(token))::run;
    }

    public static WatchSubscription discover(ClassicDiscoveryOptions options, Consumer<ALLBlueDevice> listener,
            Runnable onComplete, Consumer<Throwable> onError) {
        // Queue completion behind the last sighting, off the native callback thread.
        Delivery<Runnable> events = new Delivery<>(Runnable::run);
        CompletableFuture<Long> registration = new CompletableFuture<>();
        Runnable stop = events.subscription(() -> CoreNative.stop(registration.join()));
        try {
            registration.complete(Desktop.call(() -> CoreNative.discoverClassic(options.includeCached(), new Events() {
                @Override public void device(DeviceRecord record) {
                    ALLBlueDevice value = Desktop.device(record);
                    events.offer(() -> listener.accept(value));
                }
                @Override public void complete() {
                    events.offer(() -> { try { onComplete.run(); } finally { stop.run(); } });
                }
            })));
        } catch (RuntimeException error) {
            registration.completeExceptionally(error);
            events.stop();
            onError.accept(error);
            return () -> {};
        }
        return stop::run;
    }

    /** Starts discovery with optional user-initiated access and cancellable native startup. */
    public static WatchSubscription discover(Transport transport, boolean interactive,
            Predicate<ALLBlueDevice> filter, Consumer<ALLBlueDevice> listener,
            Runnable onComplete, Consumer<Throwable> onError) {
        if (!interactive) return discover(transport, filter, listener, onComplete, onError);
        Objects.requireNonNull(transport);
        Objects.requireNonNull(listener);
        Objects.requireNonNull(onComplete);
        Objects.requireNonNull(onError);
        final OpenOperation operation;
        try { operation = new OpenOperation(null); }
        catch (RuntimeException error) { onError.accept(error); return () -> {}; }

        // The discovery worker alone accesses the published watcher.
        long[] watcher = {0};
        try {
            return Discovery.start(() -> Desktop.call(() -> {
                if (watcher[0] == 0) watcher[0] = CoreNative.openInteractiveDiscovery(transport.code(), operation.handle());
                DeviceRecord record = CoreNative.nextDevice(watcher[0]);
                return record == null ? null : Desktop.device(record);
            }), () -> {
                try {
                    if (watcher[0] != 0) CoreNative.closeDiscovery(watcher[0]);
                } finally { operation.close(); }
            }, device -> {
                if (filter == null || filter.test(device)) listener.accept(device);
            }, onComplete, onError, operation::cancel);
        } catch (RuntimeException | Error failure) {
            operation.close();
            throw failure;
        }
    }

    /** Delivers ordered device events until cancellation, disconnection, or a terminal failure. */
    public static WatchSubscription discover(Transport transport, Predicate<ALLBlueDevice> filter,
            Consumer<ALLBlueDevice> listener, Runnable onComplete, Consumer<Throwable> onError) {
        Objects.requireNonNull(transport);
        Objects.requireNonNull(listener);
        Objects.requireNonNull(onComplete);
        Objects.requireNonNull(onError);
        if (transport == Transport.CLASSIC) {
            return discover(new ClassicDiscoveryOptions(), device -> {
                if (filter == null || filter.test(device)) listener.accept(device);
            }, onComplete, onError);
        }
        long handle;
        try { handle = Desktop.call(() -> CoreNative.openDiscovery(transport.code())); }
        catch (RuntimeException error) {
            onError.accept(error);
            return () -> {};
        }
        return Discovery.start(() -> {
            DeviceRecord record = Desktop.call(() -> CoreNative.nextDevice(handle));
            return record == null ? null : Desktop.device(record);
        }, () -> CoreNative.closeDiscovery(handle), device -> {
            if (filter == null || filter.test(device)) listener.accept(device);
        }, onComplete, onError);
    }

    public static WatchSubscription discover(Transport transport, Consumer<ALLBlueDevice> listener,
            Runnable onComplete, Consumer<Throwable> onError) {
        return discover(transport, null, listener, onComplete, onError);
    }
}
