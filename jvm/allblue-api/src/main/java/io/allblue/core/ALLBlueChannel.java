package io.allblue.core;

import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.function.Consumer;

public interface ALLBlueChannel extends AutoCloseable {
    ConnectionState state();
    /** Null before disconnect. Drivers without an observed cause report UNKNOWN. */
    default DisconnectReason disconnectReason() {
        return state() == ConnectionState.DISCONNECTED ? new DisconnectReason(DisconnectReason.Kind.UNKNOWN, null) : null;
    }
    /** Observed socket endpoints, or null when unavailable. */
    default NetInfo netInfo() { return null; }
    int maxPacketSize();

    default void write(byte[] data, WriteMode mode, Boolean withResponse, String characteristicUuid) {
        throw new UnsupportedOperationException("This channel does not support GATT writes");
    }
    default CompletableFuture<Void> writeAsync(byte[] data, WriteMode mode, Boolean withResponse,
                                               String characteristicUuid, Executor executor) {
        return CompletableFuture.runAsync(() -> write(data, mode, withResponse, characteristicUuid), executor);
    }
    default void checkTerminalError() {}
    default WriteReport writeReport(byte[] data, Runnable onSubmitted) {
        return writeReport(data, WriteMode.DEFAULT, onSubmitted);
    }
    default WriteReport writeReport(byte[] data, WriteMode mode, Runnable onSubmitted) {
        throw new UnsupportedOperationException("This driver does not implement write reports");
    }
    default WriteReport writeReport(byte[] data, WriteMode mode, Boolean withResponse, String characteristicUuid,
                                    Runnable onSubmitted) {
        throw new UnsupportedOperationException("This driver does not implement targeted GATT write reports");
    }
    default CompletableFuture<WriteReport> writeReportAsync(byte[] data, WriteMode mode, Boolean withResponse,
            String characteristicUuid, Runnable onSubmitted, Executor executor) {
        return CompletableFuture.supplyAsync(() -> writeReport(data, mode, withResponse, characteristicUuid,
                onSubmitted), executor);
    }
    default CompletableFuture<WriteReport> writeReportAsync(byte[] data, WriteMode mode, Runnable onSubmitted,
                                                          Executor executor) {
        return CompletableFuture.supplyAsync(() -> writeReport(data, mode, onSubmitted), executor);
    }
    default CompletableFuture<Void> writeAsync(ByteBuffer buffer, WriteMode mode, Executor executor) {
        return CompletableFuture.runAsync(() -> write(buffer, mode), executor);
    }
    default void cancelWrites() {
        throw new UnsupportedOperationException("This driver does not implement write cancellation");
    }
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
    default WatchSubscription watchPackets(Consumer<ALLBluePacket> listener, Consumer<Throwable> onError) {
        return ChannelErrors.observe(this, watchPackets(listener), onError);
    }
    default WatchSubscription watch(Consumer<byte[]> listener, Consumer<Throwable> onError) {
        return ChannelErrors.observe(this, watch(listener), onError);
    }
    WatchSubscription watchState(Consumer<ConnectionState> listener);
    void setCustomFlow(CustomFlowConfig flow);
    InputStream asInputStream(Duration timeout);
    OutputStream asOutputStream(WriteMode mode);
    @Override void close();
}

final class ChannelErrors {
    private ChannelErrors() {}
    static WatchSubscription observe(ALLBlueChannel channel, WatchSubscription data, Consumer<Throwable> onError) {
        java.util.concurrent.atomic.AtomicBoolean reported = new java.util.concurrent.atomic.AtomicBoolean();
        Consumer<ConnectionState> inspect = state -> {
            if (state != ConnectionState.DISCONNECTED) return;
            try { channel.checkTerminalError(); }
            catch (ALLBlueException failure) {
                if (reported.compareAndSet(false, true)) onError.accept(failure);
            } catch (IllegalStateException closed) { /* Local close released the handle. */ }
        };
        WatchSubscription states;
        try { states = channel.watchState(inspect); }
        catch (RuntimeException error) { data.close(); throw error; }
        try { inspect.accept(channel.state()); }
        catch (RuntimeException error) { states.close(); data.close(); throw error; }
        return () -> { try { states.close(); } finally { data.close(); } };
    }
}
