package io.allblue.java;

import io.allblue.core.*;
import java.io.*;
import java.time.Duration;

final class ChannelStreams {
    static void checkRange(int offset, int length, int size) {
        if (offset < 0 || length < 0 || offset > size - length) throw new IndexOutOfBoundsException();
    }

    static InputStream input(ALLBlueChannel channel, Duration timeout) {
        return new InputStream() {
            @Override public int read() throws IOException {
                byte[] one = new byte[1];
                return read(one, 0, 1) == -1 ? -1 : Byte.toUnsignedInt(one[0]);
            }
            @Override public int read(byte[] b, int off, int len) throws IOException {
                ChannelStreams.checkRange(off, len, b.length);
                if (len == 0) return 0;
                try {
                    int n = channel.read(b, off, len, timeout);
                    if (n == 0) throw new java.net.SocketTimeoutException("Read timed out");
                    return n;
                } catch (ALLBlueException.Disconnected e) { return -1; }
                catch (ALLBlueException | IllegalStateException e) { throw new IOException(e); }
            }
            @Override public void close() { channel.close(); }
        };
    }
    static OutputStream output(ALLBlueChannel channel, WriteMode mode) {
        return new OutputStream() {
            @Override public void write(int b) throws IOException { write(new byte[]{(byte)b}); }
            @Override public void write(byte[] b, int off, int len) throws IOException {
                try { channel.write(b, off, len, mode); }
                catch (ALLBlueException | IllegalStateException e) { throw new IOException(e); }
            }
            @Override public void close() { channel.close(); }
        };
    }
}
