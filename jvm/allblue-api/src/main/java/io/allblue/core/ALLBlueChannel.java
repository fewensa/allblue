package io.allblue.core;

import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;

public interface ALLBlueChannel extends AutoCloseable {
    ConnectionState state();
    int maxPacketSize();

    void write(byte[] data);
    void write(byte[] data, WriteMode mode);
    void write(byte[] data, int offset, int length, WriteMode mode);
    void write(ByteBuffer buffer);
    void write(ByteBuffer buffer, WriteMode mode);
    CompletableFuture<Void> writeAsync(byte[] data);
    CompletableFuture<Void> writeAsync(byte[] data, WriteMode mode);
    CompletableFuture<Void> writeAsync(byte[] data, int offset, int length, WriteMode mode);
    CompletableFuture<Void> writeAsync(ByteBuffer buffer);
    CompletableFuture<Void> writeAsync(ByteBuffer buffer, WriteMode mode);
    byte[] read(int maxBytes, Duration timeout);
    int read(byte[] buffer, int offset, int length, Duration timeout);
    int read(ByteBuffer buffer, Duration timeout);
    CompletableFuture<byte[]> readAsync(int maxBytes, Duration timeout);
    CompletableFuture<Integer> readAsync(byte[] buffer, int offset, int length, Duration timeout);
    CompletableFuture<Integer> readAsync(ByteBuffer buffer, Duration timeout);
    byte[] readExact(int length, Duration timeout);
    void readExact(byte[] buffer, int offset, int length, Duration timeout);
    void readExact(ByteBuffer buffer, Duration timeout);
    CompletableFuture<byte[]> readExactAsync(int length, Duration timeout);
    CompletableFuture<Void> readExactAsync(byte[] buffer, int offset, int length, Duration timeout);
    CompletableFuture<Void> readExactAsync(ByteBuffer buffer, Duration timeout);
    byte[] tryRead(int maxBytes);
    int tryRead(byte[] buffer, int offset, int length);
    int tryRead(ByteBuffer buffer);
    void clearReadBuffer();
    WatchSubscription watch(Consumer<byte[]> listener);
    default WatchSubscription watchPackets(Consumer<ALLBluePacket> listener) {
        throw new UnsupportedOperationException("This channel does not support packet watching");
    }
    WatchSubscription watchState(Consumer<ConnectionState> listener);
    void setCustomFlow(CustomFlowConfig flow);
    InputStream asInputStream(Duration timeout);
    OutputStream asOutputStream(WriteMode mode);
    @Override void close();
}
