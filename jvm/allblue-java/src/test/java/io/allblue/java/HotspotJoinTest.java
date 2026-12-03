package io.allblue.java;

import io.allblue.core.*;
import java.io.File;
import java.nio.file.*;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.*;
import org.junit.jupiter.api.io.TempDir;
import static org.junit.jupiter.api.Assertions.*;

class HotspotJoinTest {
    @Test @EnabledOnOs(OS.LINUX)
    void cancellationInterruptsPendingNativeAssociation(@TempDir Path temp) throws Exception {
        Path nmcli = temp.resolve("nmcli");
        Files.copy(Paths.get("src/test/hotspot/nmcli.sh"), nmcli);
        assertTrue(nmcli.toFile().setExecutable(true));
        List<String> jars = new ArrayList<>();
        for (Class<?> type : new Class<?>[]{Consumer.class, WifiHotspot.class, WifiAccessPoint.class,
                Class.forName("io.allblue.jni.Events")})
            jars.add(new File(type.getProtectionDomain().getCodeSource().getLocation().toURI()).getPath());
        ProcessBuilder builder = new ProcessBuilder(new File(System.getProperty("java.home"), "bin/java").getPath(),
                "-Xcheck:jni", "-cp", String.join(File.pathSeparator, jars), Consumer.class.getName(), temp.toString());
        builder.environment().put("PATH", temp + File.pathSeparator + builder.environment().get("PATH"));
        Process process = builder.inheritIO().start();
        try {
            assertTrue(process.waitFor(12, TimeUnit.SECONDS));
            assertEquals(0, process.exitValue());
        } finally { process.destroyForcibly(); }
    }

    public static final class Consumer {
        public static void main(String[] args) throws Exception {
            List<WifiAccessPoint> points = WifiHotspot.scanAccessPoints(Duration.ofSeconds(2));
            boolean hasSignal = Files.exists(Paths.get(args[0], "signal"));
            if (points.size() != (hasSignal ? 3 : 2) || points.get(0).band() != WifiBand.BAND_2_GHZ
                    || points.get(1).band() != WifiBand.BAND_5_GHZ
                    || !"00:11:22:33:44:55".equals(points.get(0).bssid())
                    || !Integer.valueOf(5180).equals(points.get(1).frequencyMhz())
                    || (points.get(0).rssiDbm() != null) != hasSignal || points.get(0).seenTimestampMs() != null
                    || (hasSignal && points.get(2).security() != WifiSecurity.UNSUPPORTED))
                throw new AssertionError("Unexpected scan metadata");
            try (WifiHotspot.Cancellation token = new WifiHotspot.Cancellation()) {
                WifiHotspotConfig config = new WifiHotspotConfig("example", SsidMatch.EXACT, null,
                        WifiSecurity.OPEN, true, Duration.ofSeconds(30));
                CompletableFuture<Void> join = CompletableFuture.runAsync(() -> {
                    try (WifiHotspotSession session = WifiHotspot.connect(config, token)) {
                        throw new AssertionError("Unexpected association");
                    } catch (ALLBlueException.Cancelled expected) { }
                });
                Path active = Paths.get(args[0], "pending");
                long end = System.nanoTime() + TimeUnit.SECONDS.toNanos(4);
                while (!Files.exists(active) && System.nanoTime() < end) Thread.sleep(5);
                if (!Files.exists(active)) throw new AssertionError("Association did not start");
                token.cancelConnect();
                join.get(3, TimeUnit.SECONDS);
            }
        }
    }
}
