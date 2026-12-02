package io.allblue.jni;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.zip.*;

final class NativeArchive {
    // Only the expected regular member can become the SDK library. Archive paths
    // are never used as filesystem destinations.
    static void extract(Path archive, boolean zip, String member, Path out) throws IOException {
        try (InputStream raw = Files.newInputStream(archive)) {
            if (zip) {
                try (ZipInputStream in = new ZipInputStream(raw)) {
                    for (ZipEntry e; (e = in.getNextEntry()) != null;) {
                        if (matches(e.getName(), member) && !e.isDirectory()) {
                            Files.copy(in, out, StandardCopyOption.REPLACE_EXISTING);
                            return;
                        }
                    }
                }
            } else {
                try (DataInputStream in = new DataInputStream(new GZIPInputStream(raw))) {
                    for (;;) {
                        byte[] header = new byte[512];
                        in.readFully(header);
                        if (header[0] == 0) break;
                        String name = field(header, 0, 100);
                        long size;
                        try { size = Long.parseLong(field(header, 124, 12).trim(), 8); }
                        catch (NumberFormatException e) { throw new IOException("Invalid tar size", e); }
                        if (size < 0) throw new IOException("Negative tar size");
                        if (matches(name, member) && (header[156] == 0 || header[156] == '0')) {
                            try (OutputStream stream = Files.newOutputStream(out)) { copy(in, stream, size); }
                            return;
                        }
                        copy(in, null, size);
                        copy(in, null, (512 - size % 512) % 512);
                    }
                }
            }
        }
        throw new IOException("Missing archive member " + member);
    }

    private static boolean matches(String name, String member) {
        return name.equals(member) || name.equals("./" + member);
    }
    private static String field(byte[] header, int start, int length) {
        int end = start;
        while (end < start + length && header[end] != 0) end++;
        return new String(header, start, end - start, StandardCharsets.US_ASCII);
    }
    private static void copy(InputStream in, OutputStream out, long count) throws IOException {
        byte[] buffer = new byte[8192];
        while (count > 0) {
            int read = in.read(buffer, 0, (int) Math.min(count, buffer.length));
            if (read < 0) throw new EOFException("Truncated tar member");
            if (out != null) out.write(buffer, 0, read);
            count -= read;
        }
    }
}
