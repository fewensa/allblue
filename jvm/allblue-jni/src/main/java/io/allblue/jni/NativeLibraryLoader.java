package io.allblue.jni;

import java.io.*;
import java.nio.channels.FileChannel;
import java.nio.channels.FileLock;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import static java.nio.file.StandardCopyOption.*;
import static java.nio.file.StandardOpenOption.*;

final class NativeLibraryLoader {
    static final String VERSION = "v0.2.10";
    private static boolean bridgeLoaded;

    static synchronized void load(String pkg) {
        if ("Dalvik".equals(System.getProperty("java.vm.name"))) {
            if (!bridgeLoaded) {
                System.loadLibrary("allblue_jni");
                bridgeLoaded = true;
            }
            String stem = pkg.replace('-', '_');
            System.loadLibrary(stem);
            bind(System.mapLibraryName(stem).getBytes(StandardCharsets.UTF_8), pkg.equals("allblue-hid"));
            return;
        }
        try {
            if (!bridgeLoaded) {
                String name = System.mapLibraryName("allblue_jni");
                String resource = "/io/allblue/jni/" + platform() + "-" + arch() + "/" + name;
                try (InputStream input = NativeLibraryLoader.class.getResourceAsStream(resource)) {
                    if (input == null) throw new IOException("Missing JNI bridge " + resource);
                    Path library = Files.createTempFile("allblue-jni-", name);
                    library.toFile().deleteOnExit();
                    Files.copy(input, library, REPLACE_EXISTING);
                    System.load(library.toString());
                }
                bridgeLoaded = true;
            }
            Properties pins = new Properties();
            try (InputStream input = NativeLibraryLoader.class.getResourceAsStream("/io/allblue/native-hashes.properties")) {
                if (input == null) throw new IOException("Missing native hash registry");
                pins.load(input);
            }
            String override = System.getProperty("allblue.lib.dir", System.getenv("ALLBLUE_LIB_DIR"));
            Path library = resolve(pkg, override, System.getenv(), pins);
            bind(library.toRealPath().toString().getBytes(StandardCharsets.UTF_8), pkg.equals("allblue-hid"));
        } catch (IOException e) {
            throw (UnsatisfiedLinkError) new UnsatisfiedLinkError(e.getMessage()).initCause(e);
        }
    }

    private static native void bind(byte[] absolutePath, boolean hid);

    static String platform() {
        String os = System.getProperty("os.name").toLowerCase(Locale.ROOT);
        if (os.startsWith("mac")) return "macos";
        if (os.startsWith("windows")) return "windows";
        if (os.startsWith("linux")) return "linux";
        throw new UnsupportedOperationException(os);
    }

    static String arch() { return System.getProperty("os.arch").toLowerCase(Locale.ROOT); }
    static String target() {
        String cpu = arch();
        if (cpu.equals("amd64")) cpu = "x86_64";
        if (cpu.equals("arm64")) cpu = "aarch64";
        if (cpu.matches("i[3-6]86|x86")) cpu = "i686";
        if (platform().equals("macos")) return "macos-universal";
        if (platform().equals("windows")) return "windows-" + cpu;
        if (cpu.matches("arm|armv7l?")) return "linux-armv7-gnueabihf";
        return "linux-" + cpu + "-gnu";
    }

    private static Path directory(Path dir, String stem) throws IOException {
        for (String candidate : new String[]{stem, stem + "_ffi"}) {
            Path lib = dir.resolve(System.mapLibraryName(candidate));
            if (Files.isRegularFile(lib)) return lib;
        }
        throw new IOException("Missing native library " + stem + " in " + dir);
    }

    private static Path fromSource(String pkg, String stem, Map<String, String> env) throws IOException {
        Path root = Paths.get("").toAbsolutePath();
        while (root != null && !Files.exists(root.resolve("rust/crates/" + pkg + "-ffi/Cargo.toml"))) {
            root = root.getParent();
        }
        if (root == null) throw new IOException("Building from source requires an ALLBlue checkout");
        Path target = Paths.get(env.getOrDefault("CARGO_TARGET_DIR", root.resolve("rust/target").toString())).toAbsolutePath();
        ProcessBuilder build = new ProcessBuilder("cargo", "build", "--profile", "release-ffi", "--offline",
                "--target-dir", target.toString(), "-p", pkg + "-ffi").directory(root.resolve("rust").toFile());
        build.environment().put("CARGO_BUILD_JOBS", "4");
        Process process = build.inheritIO().start();
        try {
            if (process.waitFor() != 0) throw new IOException("Native source build failed");
        } catch (InterruptedException e) {
            process.destroy();
            Thread.currentThread().interrupt();
            throw new IOException("Interrupted native build", e);
        }
        try {
            return directory(target.resolve("release-ffi"), stem);
        } catch (IOException primary) {
            Path fallback = target.resolve("release");
            if (Files.isDirectory(fallback)) {
                try {
                    return directory(fallback, stem);
                } catch (IOException ignored) {
                    throw primary;
                }
            }
            throw primary;
        }
    }

    private static Path defaultCache(Map<String, String> env) {
        Path home = Paths.get(System.getProperty("user.home"));
        if (platform().equals("macos")) return home.resolve("Library/Caches/allblue");
        if (platform().equals("windows")) return Paths.get(env.getOrDefault("LOCALAPPDATA",
                home.resolve("AppData/Local").toString()), "allblue/cache");
        return home.resolve(".cache/allblue");
    }

    static synchronized Path resolve(String pkg, String override, Map<String, String> env, Properties pins)
            throws IOException {
        String stem = pkg.replace('-', '_');
        if (override != null && !override.isEmpty()) return directory(Paths.get(override), stem);
        if ("1".equals(env.get("ALLBLUE_BUILD_FROM_SOURCE"))) return fromSource(pkg, stem, env);
        Path cache = Paths.get(env.getOrDefault("ALLBLUE_CACHE_DIR", defaultCache(env).toString()));
        String target = target();
        boolean zip = target.startsWith("windows");
        String asset = pkg + "-" + VERSION + "-" + target + (zip ? ".zip" : ".tar.gz");
        String member = (zip ? "bin/" : "lib/") + System.mapLibraryName(stem);
        Path dest = cache.resolve(VERSION).resolve(pkg).resolve(target);
        Path library = dest.resolve(member);
        Path marker = dest.resolve(".complete");
        if (verified(library, marker)) return library;
        Files.createDirectories(cache);
        Path lock = cache.resolve(VERSION + "-" + pkg + "-" + target + ".lock");
        try (FileChannel channel = FileChannel.open(lock, CREATE, WRITE); FileLock guard = channel.lock()) {
            if (verified(library, marker)) return library;
            if ("1".equals(env.get("ALLBLUE_OFFLINE"))) throw new IOException("Offline cache miss for " + asset);
            String pin = pins.getProperty(asset);
            if (pin == null) pin = releaseChecksum(env, asset);
            if (!validPin(pin)) throw new IOException("Invalid SHA-256 pin for " + asset);
            Files.createDirectories(library.getParent());
            Path archive = Files.createTempFile(cache, "release-", ".tmp");
            Path staged = Files.createTempFile(library.getParent(), "library-", ".tmp");
            Path stamp = Files.createTempFile(dest, "marker-", ".tmp");
            try {
                try (InputStream in = open(env, asset)) { Files.copy(in, archive, REPLACE_EXISTING); }
                if (!digest(archive).equalsIgnoreCase(pin)) throw new IOException("SHA-256 mismatch for " + asset);
                NativeArchive.extract(archive, zip, member, staged);
                Files.write(stamp, (digest(staged) + "\n").getBytes(StandardCharsets.US_ASCII));
                Files.move(staged, library, REPLACE_EXISTING, ATOMIC_MOVE);
                Files.move(stamp, marker, REPLACE_EXISTING, ATOMIC_MOVE);
                return library;
            } finally {
                Files.deleteIfExists(stamp);
                Files.deleteIfExists(staged);
                Files.deleteIfExists(archive);
            }
        }
    }

    private static InputStream open(Map<String, String> env, String file) throws IOException {
        java.net.URLConnection connection = new java.net.URL(downloadUrl(env, file)).openConnection();
        connection.setConnectTimeout(10000);
        connection.setReadTimeout(60000);
        return connection.getInputStream();
    }

    private static boolean validPin(String pin) {
        return pin.matches("[0-9a-fA-F]{64}") && !pin.matches("0{64}");
    }

    private static String releaseChecksum(Map<String, String> env, String asset) throws IOException {
        String digest = null;
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(open(env, "SHA256SUMS.txt"),
                StandardCharsets.US_ASCII))) {
            for (String line; (line = reader.readLine()) != null;) {
                int split = line.indexOf("  ");
                if (split < 0 || !line.substring(split + 2).equals(asset)) continue;
                if (digest != null) throw new IOException("Duplicate checksum for " + asset);
                digest = line.substring(0, split);
            }
        }
        if (digest == null) throw new IOException("Missing checksum for " + asset);
        return digest;
    }

    static String downloadUrl(Map<String, String> env, String asset) {
        String mirror = env.getOrDefault("ALLBLUE_MIRROR_URL", "https://github.com/fewensa/allblue/releases/download")
                .replaceAll("/+$", "");
        return mirror + "/" + VERSION + "/" + asset;
    }

    private static boolean verified(Path file, Path marker) throws IOException {
        return Files.isRegularFile(file) && Files.isRegularFile(marker) && Files.size(marker) <= 66
                && digest(file).equals(new String(Files.readAllBytes(marker), StandardCharsets.US_ASCII).trim());
    }

    static String digest(Path file) throws IOException {
        try {
            MessageDigest hash = MessageDigest.getInstance("SHA-256");
            try (InputStream in = Files.newInputStream(file)) {
                byte[] buffer = new byte[8192];
                for (int n; (n = in.read(buffer)) != -1;) hash.update(buffer, 0, n);
            }
            StringBuilder result = new StringBuilder(64);
            for (byte b : hash.digest()) result.append(String.format("%02x", b));
            return result.toString();
        } catch (NoSuchAlgorithmException e) { throw new AssertionError(e); }
    }
}
