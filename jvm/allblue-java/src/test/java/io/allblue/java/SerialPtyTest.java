package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.SerialEndpoint;
import java.io.*;
import java.time.Duration;
import java.util.concurrent.*;
import org.junit.jupiter.api.*;
import org.junit.jupiter.api.condition.*;
import static org.junit.jupiter.api.Assertions.*;

@EnabledOnOs(OS.LINUX)
@Timeout(15)
class SerialPtyTest {
    @Test void binaryRoundTripWithIndependentPtyPeer() throws Exception {
        String peer = String.join("\n",
            "import os, pty, sys",
            "master, slave = pty.openpty()",
            "print(os.ttyname(slave), flush=True)",
            "data = bytearray()",
            "while len(data) < 256: data.extend(os.read(master, 256 - len(data)))",
            "assert data == bytes(range(256))",
            "os.write(master, bytes(reversed(data)))",
            "sys.stdin.buffer.read(1)");
        Process process = new ProcessBuilder("python3", "-u", "-c", peer).redirectError(ProcessBuilder.Redirect.INHERIT).start();
        try (BufferedReader lines = new BufferedReader(new InputStreamReader(process.getInputStream()))) {
            String path = lines.readLine();
            assertNotNull(path);
            byte[] tx = new byte[256], rx = new byte[256];
            for (int i = 0; i < 256; i++) { tx[i] = (byte)i; rx[i] = (byte)(255 - i); }
            try (ALLBlueChannel ch = ALLBlue.openAsync(SerialEndpoint.builder(path).baudRate(115200).build()).get();
                 ByteArrayOutputStream watched = new ByteArrayOutputStream()) {
                CountDownLatch seen = new CountDownLatch(1);
                try (WatchSubscription sub = ch.watch(bytes -> {
                    watched.write(bytes, 0, bytes.length);
                    if (watched.size() >= 256) seen.countDown();
                })) {
                    ch.write(tx);
                    assertArrayEquals(rx, ch.readExact(256, Duration.ofSeconds(3)));
                    assertTrue(seen.await(2, TimeUnit.SECONDS));
                    assertArrayEquals(rx, watched.toByteArray());
                }
            }
            process.getOutputStream().close();
            assertTrue(process.waitFor(2, TimeUnit.SECONDS));
            assertEquals(0, process.exitValue());
        } finally { process.destroyForcibly(); }
    }

    @Test void snapshotAndDiscoveryCanBeFilteredAndStopped() throws Exception {
        assertTrue(ALLBlue.devicesAsync(Transport.SERIAL, d -> false).get().isEmpty());
        try (WatchSubscription sub = ALLBlue.discover(Transport.SERIAL, d -> false,
                d -> fail("Filtered device delivered"))) { sub.cancel(); }
    }
}
