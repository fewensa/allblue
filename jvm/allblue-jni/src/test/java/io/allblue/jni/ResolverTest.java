package io.allblue.jni;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.zip.*;
import org.junit.jupiter.api.*;
import org.junit.jupiter.api.io.TempDir;
import static org.junit.jupiter.api.Assertions.*;

class ResolverTest {
    @TempDir Path temp;
    final String name = System.mapLibraryName("allblue");
    final boolean zip = NativeLibraryLoader.platform().equals("windows");
    final String member = (zip ? "bin/" : "lib/") + name;
    final String asset = "allblue-" + NativeLibraryLoader.VERSION + "-" + NativeLibraryLoader.target()
            + (zip ? ".zip" : ".tar.gz");
    final Properties pins = new Properties();
    final byte[] payload = {65, 66, 0, 10};
    final Map<String, String> env = new HashMap<>();

    @BeforeEach void setup() {
        env.put("ALLBLUE_CACHE_DIR", temp.resolve("cache").toString());
        env.put("ALLBLUE_MIRROR_URL", temp.resolve("mirror").toUri().toString());
    }

    private Path resolve() throws IOException { return NativeLibraryLoader.resolve("allblue", null, env, pins); }

    private void serve(String entry) throws IOException {
        Path archive = temp.resolve("mirror").resolve(NativeLibraryLoader.VERSION).resolve(asset);
        Files.createDirectories(archive.getParent());
        if (zip) {
            try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(archive))) {
                out.putNextEntry(new ZipEntry(entry));
                out.write(payload);
                out.closeEntry();
            }
        } else {
            try (GZIPOutputStream out = new GZIPOutputStream(Files.newOutputStream(archive))) {
                byte[] header = new byte[512];
                byte[] path = entry.getBytes(StandardCharsets.US_ASCII);
                System.arraycopy(path, 0, header, 0, path.length);
                byte[] size = String.format("%011o", payload.length).getBytes(StandardCharsets.US_ASCII);
                System.arraycopy(size, 0, header, 124, size.length);
                header[156] = '0';
                Arrays.fill(header, 148, 156, (byte)' ');
                int sum = 0;
                for (byte b : header) sum += Byte.toUnsignedInt(b);
                byte[] checksum = String.format("%06o", sum).getBytes(StandardCharsets.US_ASCII);
                System.arraycopy(checksum, 0, header, 148, checksum.length);
                header[154] = 0;
                out.write(header);
                out.write(payload);
                out.write(new byte[512 - payload.length + 1024]);
            }
        }
        pins.setProperty(asset, NativeLibraryLoader.digest(archive));
    }

    @Test void overrideHasPriorityAndFailsClosedWhenIncomplete() throws IOException {
        env.put("ALLBLUE_BUILD_FROM_SOURCE", "1");
        env.put("ALLBLUE_OFFLINE", "1");
        String dir = temp.toString();
        assertThrows(IOException.class, () -> NativeLibraryLoader.resolve("allblue", dir, env, pins));
        Files.write(temp.resolve(name), payload);
        assertEquals(temp.resolve(name), NativeLibraryLoader.resolve("allblue", dir, env, pins));
    }

    @Test void concurrentColdInstallWarmOfflineAndCorruptCacheRecovery() throws Exception {
        serve(member);
        ExecutorService workers = Executors.newFixedThreadPool(4);
        Path library;
        try {
            List<Future<Path>> results = workers.invokeAll(Collections.nCopies(8, this::resolve));
            library = results.get(0).get();
            for (Future<Path> result : results) assertEquals(library, result.get());
        } finally { workers.shutdownNow(); }
        env.put("ALLBLUE_OFFLINE", "1");
        assertArrayEquals(payload, Files.readAllBytes(resolve()));
        Files.write(library, new byte[]{9});
        assertThrows(IOException.class, this::resolve);
        env.remove("ALLBLUE_OFFLINE");
        assertArrayEquals(payload, Files.readAllBytes(resolve()));
    }

    @Test void rejectsMissingPinsHashMismatchAndMissingMemberBeforePublication() throws Exception {
        assertThrows(IOException.class, this::resolve);
        serve(member);
        pins.setProperty(asset, "1".repeat(64));
        assertTrue(assertThrows(IOException.class, this::resolve).getMessage().contains("SHA-256 mismatch"));
        serve("../" + name);
        assertTrue(assertThrows(IOException.class, this::resolve).getMessage().contains("Missing archive member"));
        try (java.util.stream.Stream<Path> files = Files.walk(temp.resolve("cache"))) {
            assertFalse(files.anyMatch(p -> p.endsWith(".complete") || p.endsWith(name) || p.toString().endsWith(".tmp")));
        }
    }

    @Test void releaseChecksumRequiresOneExactValidAsset() throws IOException {
        serve(member);
        String sum = pins.getProperty(asset);
        pins.clear();
        Path sums = temp.resolve("mirror").resolve(NativeLibraryLoader.VERSION).resolve("SHA256SUMS.txt");
        for (String entry : List.of(sum + "  other", sum + " " + asset, "bad  " + asset,
                "0".repeat(64) + "  " + asset, "1".repeat(64) + "  " + asset,
                sum + "  " + asset + "\n" + sum + "  " + asset)) {
            Files.writeString(sums, entry);
            assertThrows(IOException.class, this::resolve);
        }
        Files.writeString(sums, sum.toUpperCase(Locale.ROOT) + "  " + asset + "\n");
        assertArrayEquals(payload, Files.readAllBytes(resolve()));
    }

    @Test void normalizesTrailingSlashesOnMirrorUrl() throws IOException {
        String expected = "https://mirror.example/allblue/" + NativeLibraryLoader.VERSION + "/" + asset;
        assertEquals(expected, NativeLibraryLoader.downloadUrl(
                Map.of("ALLBLUE_MIRROR_URL", "https://mirror.example/allblue///"), asset));
        assertEquals(expected, NativeLibraryLoader.downloadUrl(
                Map.of("ALLBLUE_MIRROR_URL", "https://mirror.example/allblue/"), asset));
        assertEquals(expected, NativeLibraryLoader.downloadUrl(
                Map.of("ALLBLUE_MIRROR_URL", "https://mirror.example/allblue"), asset));

        serve(member);
        env.put("ALLBLUE_MIRROR_URL", temp.resolve("mirror").toUri().toString() + "///");
        assertArrayEquals(payload, Files.readAllBytes(resolve()));
    }
}
