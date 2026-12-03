package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import java.io.File;
import java.util.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.*;
import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

class ClassicInquiryTest {
    @Test @EnabledOnOs(OS.LINUX)
    void liveInquiryEndsWhenTheAdapterStops() throws Exception {
        assumeTrue(new ProcessBuilder("pkg-config", "--exists", "gio-2.0").start().waitFor() == 0,
                "The isolated D-Bus fixture uses GLib");
        List<String> jars = new ArrayList<>();
        for (Class<?> type : new Class<?>[]{Consumer.class, ALLBlue.class, WatchSubscription.class,
                Class.forName("io.allblue.jni.Events")}) {
            jars.add(new File(type.getProtectionDomain().getCodeSource().getLocation().toURI()).getPath());
        }
        Process process = new ProcessBuilder("dbus-run-session", "--", "sh", "src/test/bluez/inquiry.sh",
                new File(System.getProperty("java.home"), "bin/java").getPath(), "-Xcheck:jni",
                "-cp", String.join(File.pathSeparator, jars), Consumer.class.getName()).inheritIO().start();
        try {
            assertTrue(process.waitFor(25, TimeUnit.SECONDS));
            assertEquals(0, process.exitValue());
        } finally { process.destroyForcibly(); }
    }

    public static final class Consumer {
        public static void main(String[] args) throws Exception {
            try (ALLBlueChannel channel = ALLBlue.open(BleEndpoint.builder("cached").build())) {
                channel.write(new byte[]{3});
            }
            try (ALLBlueChannel channel = ALLBlue.open(BleEndpoint.builder("cached")
                    .serviceSelectionOrder(BleServiceSelectionOrder.DECLARATION_ORDER).build())) {
                channel.write(new byte[]{1}, WriteMode.DEFAULT, true, null);
                channel.write(new byte[]{2}, WriteMode.DEFAULT, false, "0000a002-0000-1000-8000-00805f9b34fb");
            }
            for (boolean cached : new boolean[]{false, true}) {
                List<String> seen = new ArrayList<>();
                CompletableFuture<Void> end = new CompletableFuture<>();
                try (WatchSubscription watch = ALLBlue.discover(new ClassicDiscoveryOptions(cached),
                        device -> seen.add(device.id()), () -> end.complete(null), end::completeExceptionally)) {
                    end.get(5, TimeUnit.SECONDS);
                    List<String> expected = cached ? Arrays.asList("cached", "live") : Collections.singletonList("live");
                    if (!expected.equals(seen)) throw new AssertionError(seen);
                }
            }
        }
    }
}
