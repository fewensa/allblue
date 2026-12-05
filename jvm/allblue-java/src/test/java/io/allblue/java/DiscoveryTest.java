package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.UsbEndpoint;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class DiscoveryTest {
    @Test void supportedTransportsMatchesDiscovery() {
        java.util.Set<Transport> available = ALLBlue.supportedTransports();
        assertTrue(available.contains(Transport.NET));
        assertFalse(available.contains(Transport.ALL));
        assertEquals(!available.isEmpty(), ALLBlue.supportsTransport(Transport.ALL));
        for (Transport kind : available) assertTrue(ALLBlue.supportsTransport(kind));
    }

    @Test void discoveredUsbEndpointPreservesId() {
        ALLBlueDevice device = new ALLBlueDevice("usb:port-2", null, Transport.USB, new UsbDetail(1, 2, 0, null));
        assertEquals(device.id(), ((UsbEndpoint)device.toEndpoint()).deviceId());
    }

    @Test void devicePrecedesCompletionAndReleaseRunsOnce() throws Exception {
        BlockingQueue<String> events = new LinkedBlockingQueue<>();
        AtomicInteger reads = new AtomicInteger();
        ALLBlueDevice device = new ALLBlueDevice("id", "port", Transport.SERIAL,
                new SerialDetail("port", 0, 0, null));
        WatchSubscription watch = Discovery.start(() -> {
            if (reads.getAndIncrement() == 0) return device;
            throw new ALLBlueException.Disconnected("done");
        }, () -> events.add("release"), d -> events.add(d.id()), () -> events.add("complete"),
                e -> events.add("error"));
        assertEquals("id", events.poll(2, TimeUnit.SECONDS));
        assertEquals("release", events.poll(2, TimeUnit.SECONDS));
        assertEquals("complete", events.poll(2, TimeUnit.SECONDS));
        watch.cancel();
        assertTrue(events.isEmpty());
    }

    @Test void terminalErrorIsDeliveredOnce() throws Exception {
        RuntimeException failure = new ALLBlueException.Io("scan failed");
        CompletableFuture<Throwable> received = new CompletableFuture<>();
        AtomicInteger completed = new AtomicInteger();
        WatchSubscription watch = Discovery.start(() -> { throw failure; }, () -> {}, d -> {},
                completed::incrementAndGet, received::complete);
        assertSame(failure, received.get(2, TimeUnit.SECONDS));
        watch.cancel();
        assertEquals(0, completed.get());
    }

    @Test void cancellationCompletesAnIdleScanOnce() {
        AtomicInteger complete = new AtomicInteger();
        WatchSubscription watch = Discovery.start(() -> null, () -> {}, d -> {},
                complete::incrementAndGet, e -> fail(e));
        watch.cancel();
        watch.cancel();
        assertEquals(1, complete.get());
    }
}
