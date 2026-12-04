package io.allblue.java;

import io.allblue.core.*;
import io.allblue.jni.*;
import java.io.*;
import java.nio.*;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;
import java.util.function.LongFunction;
import java.util.concurrent.Executor;

class NativeChannel implements ALLBlueChannel {
    private static final int WRITE = 0, READ = 1, EXACT = 2, TRY = 3;
    final NativeResource handle;

    private final Terminal terminal;

    // Retained by the cleanup action independently of the channel owner.
    private static final class Terminal {
        DisconnectReason reason;

        static DisconnectReason read(long token) {
            int code = CoreNative.disconnectKind(token);
            if (code == 0) return null;
            DisconnectReason.Kind[] kinds = DisconnectReason.Kind.values();
            DisconnectReason.Kind kind = code > 0 && code <= kinds.length ? kinds[code - 1] : DisconnectReason.Kind.UNKNOWN;
            ALLBlueException diagnostic = null;
            try { CoreNative.checkDisconnectDiagnostic(token); }
            catch (NativeFailure error) { diagnostic = ALLBlueException.fromStatus(error.code, error.getMessage()); }
            return new DisconnectReason(kind, diagnostic);
        }

        void close(long token) {
            try { CoreNative.close(token); }
            finally { reason = read(token); }
        }
    }

    private final NetInfo netInfo;
    @Override public NetInfo netInfo() { return netInfo; }

    NativeChannel(long token) { this(token, false); }
    NativeChannel(long token, boolean tcp) {
        terminal = new Terminal();
        handle = new NativeResource(token, terminal::close, CoreNative::free,
                e -> ALLBlueException.fromStatus(e.code, e.getMessage()));
        netInfo = tcp ? handle.use(Net::snapshot) : null;
    }

    static NativeChannel loopback() { return new NativeChannel(CoreNative.loopback()); }
    void pushFlow(byte[] packet) { handle.use(h -> { CoreNative.pushFlow(h, packet); return null; }); }

    private int transfer(int op, byte[] array, int offset, int length, Duration timeout, WriteMode mode) {
        ChannelStreams.checkRange(offset, length, array.length);
        return handle.use(h -> CoreNative.transfer(h, op, array, null, offset, length, Desktop.millis(timeout), mode.code()));
    }

    private int transfer(int op, ByteBuffer buffer, Duration timeout, WriteMode mode) {
        if (op != WRITE && buffer.isReadOnly()) throw new ReadOnlyBufferException();
        int position = buffer.position();
        int length = buffer.remaining();
        int count;
        if (buffer.isDirect()) {
            count = handle.use(h -> CoreNative.transfer(h, op, null, buffer, position, length, Desktop.millis(timeout), mode.code()));
        } else if (buffer.hasArray()) {
            count = transfer(op, buffer.array(), buffer.arrayOffset() + position, length, timeout, mode);
        } else {
            // Read-only heap views hide their array, but remain valid write sources.
            byte[] staging = new byte[length];
            buffer.duplicate().get(staging);
            count = transfer(op, staging, 0, length, timeout, mode);
        }
        buffer.position(position + count);
        return count;
    }

    private byte[] receive(int op, int size, Duration timeout) {
        byte[] array = new byte[size];
        int n = transfer(op, array, 0, size, timeout, WriteMode.DEFAULT);
        return n == size ? array : Arrays.copyOf(array, n);
    }

    @Override public ConnectionState state() { return handle.inspect(h -> ConnectionState.values()[CoreNative.state(h)], () -> ConnectionState.DISCONNECTED); }
    @Override public DisconnectReason disconnectReason() {
        return handle.inspect(Terminal::read, () -> terminal.reason);
    }
    @Override public int maxPacketSize() { return handle.use(CoreNative::maxPacketSize); }

    @Override public void write(byte[] data, WriteMode mode, Boolean withResponse, String characteristicUuid) {
        Objects.requireNonNull(data);
        handle.use(h -> {
            CoreNative.writeCharacteristic(h, data, Net.utf8(characteristicUuid),
                    withResponse == null ? -1 : (withResponse ? 1 : 0), mode.code());
            return null;
        });
    }

    @Override public void checkTerminalError() {
        handle.use(h -> { CoreNative.checkTerminalError(h); return null; });
    }

    private static final class Submitted extends Events {
        final Runnable callback;
        volatile CompletableFuture<Void> delivery;
        Submitted(Runnable callback) { this.callback = callback; }
        @Override public void complete() {
            // A listener can close or cancel the channel without waiting inside the native write gate.
            delivery = CompletableFuture.runAsync(callback, Desktop.IO);
        }
    }

    @Override public WriteReport writeReport(byte[] data, WriteMode mode, Runnable onSubmitted) {
        return progress(0, data, null, 0, data.length, mode, onSubmitted);
    }

    private WriteReport progress(long ticket, byte[] data, ByteBuffer direct, int offset, int length,
                                 WriteMode mode, Runnable onSubmitted) {
        Objects.requireNonNull(mode);
        return progress(length, onSubmitted, (h, submitted, fields) ->
                CoreNative.writeProgress(h, ticket, data, direct, offset, length, mode.code(), submitted, fields));
    }

    private interface ReportCall {
        byte[] run(long channel, Events submitted, long[] fields);
    }

    private WriteReport progress(int length, Runnable onSubmitted, ReportCall call) {
        Submitted submitted = onSubmitted == null ? null : new Submitted(onSubmitted);
        WriteReport report = handle.inspect(h -> {
            long[] fields = new long[7];
            byte[] message = call.run(h, submitted, fields);
            ALLBlueException error = fields[2] == 0 ? null : ALLBlueException.fromStatus((int)fields[2],
                    message == null ? "Write failed" : new String(message, java.nio.charset.StandardCharsets.UTF_8));
            return new WriteReport(WriteReport.Outcome.values()[(int)fields[0]],
                    WriteReport.Confirmation.values()[(int)fields[1]], fields[3], fields[4] < 0 ? null : fields[4],
                    fields[5], fields[6] != 0, error);
        }, () -> new WriteReport(WriteReport.Outcome.FAILURE, WriteReport.Confirmation.DRIVER_ACCEPTED,
                0, 0L, length, false, new ALLBlueException.Disconnected("Channel closed")));
        if (submitted != null && submitted.delivery != null) submitted.delivery.join();
        return report;
    }

    private WriteReport targeted(long ticket, byte[] data, WriteMode mode, Boolean response, String uuid,
                                 Runnable onSubmitted) {
        Objects.requireNonNull(mode);
        return progress(data.length, onSubmitted, (h, submitted, fields) -> CoreNative.targetedWriteProgress(h,
                ticket, data, Net.utf8(uuid), response == null ? -1 : (response ? 1 : 0), mode.code(), submitted, fields));
    }

    @Override public WriteReport writeReport(byte[] data, WriteMode mode, Boolean response, String uuid,
                                             Runnable onSubmitted) {
        return targeted(0, data, mode, response, uuid, onSubmitted);
    }
    @Override public CompletableFuture<WriteReport> writeReportAsync(byte[] data, WriteMode mode, Boolean response,
            String uuid, Runnable onSubmitted, Executor executor) {
        return enqueue(executor, ticket -> targeted(ticket, data, mode, response, uuid, onSubmitted));
    }
    @Override public CompletableFuture<Void> writeAsync(byte[] data, WriteMode mode, Boolean response, String uuid,
                                                        Executor executor) {
        if (!CoreNative.supportsTargetedReports()) return ALLBlueChannel.super.writeAsync(data, mode, response, uuid, executor);
        return enqueue(executor, ticket -> {
            WriteReport result = targeted(ticket, data, mode, response, uuid, null);
            if (result.error() != null) throw result.error();
            return null;
        });
    }

    @Override public void cancelWrites() {
        handle.inspect(h -> { CoreNative.cancelWrites(h); return null; }, () -> null);
    }

    @Override public void write(byte[] data) {
        write(data, WriteMode.DEFAULT);
    }

    @Override public void write(byte[] data, WriteMode mode) {
        write(data, 0, data.length, mode);
    }

    @Override public void write(byte[] data, int offset, int length, WriteMode mode) {
        transfer(WRITE, data, offset, length, Duration.ZERO, mode);
    }

    @Override public void write(ByteBuffer buffer) {
        write(buffer, WriteMode.DEFAULT);
    }

    @Override public void write(ByteBuffer buffer, WriteMode mode) {
        transfer(WRITE, buffer, Duration.ZERO, mode);
    }

    private <T> CompletableFuture<T> enqueue(Executor executor, LongFunction<T> operation) {
        Objects.requireNonNull(executor);
        long token = handle.inspect(CoreNative::prepareWrite, () -> 0L);
        NativeResource ticket = token == 0 ? null : new NativeResource(token, ignored -> {}, CoreNative::freePrepared,
                error -> ALLBlueException.fromStatus(error.code, error.getMessage()));
        CompletableFuture<T> result = new CompletableFuture<>();
        try {
            executor.execute(() -> {
                try {
                    if (!result.isCancelled()) result.complete(ticket == null ? operation.apply(0) : ticket.use(operation));
                } catch (Throwable failure) { result.completeExceptionally(failure); }
                finally { if (ticket != null) ticket.close(); }
            });
        } catch (RuntimeException | Error rejected) {
            if (ticket != null) ticket.close();
            throw rejected;
        }
        return result;
    }

    @Override public CompletableFuture<WriteReport> writeReportAsync(byte[] data, WriteMode mode, Runnable onSubmitted,
                                                                    Executor executor) {
        return enqueue(executor, ticket -> progress(ticket, data, null, 0, data.length, mode, onSubmitted));
    }

    @Override public CompletableFuture<Void> writeAsync(byte[] data) { return writeAsync(data, WriteMode.DEFAULT); }

    @Override public CompletableFuture<Void> writeAsync(byte[] data, WriteMode mode) {
        return writeAsync(data, 0, data.length, mode);
    }

    @Override public CompletableFuture<Void> writeAsync(byte[] data, int offset, int length, WriteMode mode) {
        return enqueue(Desktop.IO, ticket -> {
            if (ticket == 0) write(data, offset, length, mode);
            else {
                ChannelStreams.checkRange(offset, length, data.length);
                WriteReport report = progress(ticket, data, null, offset, length, mode, null);
                if (report.error() != null) throw report.error();
            }
            return null;
        });
    }

    @Override public CompletableFuture<Void> writeAsync(ByteBuffer buffer) { return writeAsync(buffer, WriteMode.DEFAULT); }
    @Override public CompletableFuture<Void> writeAsync(ByteBuffer buffer, WriteMode mode) {
        return writeAsync(buffer, mode, Desktop.IO);
    }

    @Override public CompletableFuture<Void> writeAsync(ByteBuffer buffer, WriteMode mode, Executor executor) {
        return enqueue(executor, ticket -> {
            if (ticket == 0) { write(buffer, mode); return null; }
            int position = buffer.position();
            int length = buffer.remaining();
            WriteReport report;
            if (buffer.isDirect()) report = progress(ticket, null, buffer, position, length, mode, null);
            else if (buffer.hasArray()) report = progress(ticket, buffer.array(), null, buffer.arrayOffset() + position, length, mode, null);
            else {
                byte[] copy = new byte[length];
                buffer.duplicate().get(copy);
                report = progress(ticket, copy, null, 0, length, mode, null);
            }
            if (report.error() != null) throw report.error();
            buffer.position(position + length);
            return null;
        });
    }

    @Override public byte[] read(int maxBytes, Duration timeout) {
        return receive(READ, maxBytes, timeout);
    }

    @Override public int read(byte[] buffer, int offset, int length, Duration timeout) {
        return transfer(READ, buffer, offset, length, timeout, WriteMode.DEFAULT);
    }

    @Override public int read(ByteBuffer buffer, Duration timeout) {
        return transfer(READ, buffer, timeout, WriteMode.DEFAULT);
    }

    @Override public CompletableFuture<byte[]> readAsync(int maxBytes, Duration timeout) {
        return CompletableFuture.supplyAsync(() -> read(maxBytes, timeout), Desktop.IO);
    }

    @Override public CompletableFuture<Integer> readAsync(byte[] buffer, int offset, int length, Duration timeout) {
        return CompletableFuture.supplyAsync(() -> read(buffer, offset, length, timeout), Desktop.IO);
    }

    @Override public CompletableFuture<Integer> readAsync(ByteBuffer buffer, Duration timeout) {
        return CompletableFuture.supplyAsync(() -> read(buffer, timeout), Desktop.IO);
    }

    @Override public byte[] readExact(int length, Duration timeout) {
        return receive(EXACT, length, timeout);
    }

    @Override public void readExact(byte[] buffer, int offset, int length, Duration timeout) {
        transfer(EXACT, buffer, offset, length, timeout, WriteMode.DEFAULT);
    }

    @Override public void readExact(ByteBuffer buffer, Duration timeout) {
        transfer(EXACT, buffer, timeout, WriteMode.DEFAULT);
    }

    @Override public CompletableFuture<byte[]> readExactAsync(int length, Duration timeout) {
        return CompletableFuture.supplyAsync(() -> readExact(length, timeout), Desktop.IO);
    }

    @Override public CompletableFuture<Void> readExactAsync(byte[] buffer, int offset, int length, Duration timeout) {
        return CompletableFuture.runAsync(() -> readExact(buffer, offset, length, timeout), Desktop.IO);
    }

    @Override public CompletableFuture<Void> readExactAsync(ByteBuffer buffer, Duration timeout) {
        return CompletableFuture.runAsync(() -> readExact(buffer, timeout), Desktop.IO);
    }

    @Override public byte[] tryRead(int maxBytes) {
        return receive(TRY, maxBytes, Duration.ZERO);
    }

    @Override public int tryRead(byte[] buffer, int offset, int length) {
        return transfer(TRY, buffer, offset, length, Duration.ZERO, WriteMode.DEFAULT);
    }

    @Override public int tryRead(ByteBuffer buffer) {
        return transfer(TRY, buffer, Duration.ZERO, WriteMode.DEFAULT);
    }

    @Override public void clearReadBuffer() { handle.use(h -> { CoreNative.clear(h); return null; }); }

    private static Events packetEvents(Delivery<byte[]> delivery) {
        return new Events() {
            @Override public void packet(int id, byte[] bytes) { delivery.offer(bytes); }
        };
    }

    @Override public WatchSubscription watch(Consumer<byte[]> listener) {
        Delivery<byte[]> delivery = new Delivery<>(listener);
        Events events = packetEvents(delivery);
        return handle.watch(h -> CoreNative.watch(h, events, false), CoreNative::unwatch, delivery)::run;
    }

    @Override public WatchSubscription watchPackets(Consumer<ALLBluePacket> listener) {
        Delivery<ALLBluePacket> delivery = new Delivery<>(listener);
        Events events = new Events() {
            @Override public void receivedPacket(byte[] data, String service, String characteristic) {
                delivery.offer(new ALLBluePacket(data, service, characteristic));
            }
            @Override public void receivedPacket(byte[] data, String service, String characteristic, int kind,
                                                 String remoteIp, int remotePort, String source) {
                delivery.offer(new ALLBluePacket(data, service, characteristic, PacketKind.values()[kind],
                        remoteIp, remoteIp == null ? null : remotePort, source));
            }
        };
        return handle.watch(h -> CoreNative.watchPackets(h, events), CoreNative::unwatch, delivery)::run;
    }

    private static Events stateEvents(Delivery<ConnectionState> delivery) {
        return new Events() {
            @Override public void state(int state) { delivery.offer(ConnectionState.values()[state]); }
        };
    }

    @Override public WatchSubscription watchState(Consumer<ConnectionState> listener) {
        Delivery<ConnectionState> delivery = new Delivery<>(listener);
        Events events = stateEvents(delivery);
        return handle.watch(h -> CoreNative.watch(h, events, true), CoreNative::unwatch, delivery)::run;
    }

    @Override public void setCustomFlow(CustomFlowConfig config) {
        Desktop.requireOutsideParser();
        handle.configure(h -> CoreNative.flow(h, Desktop.parser(config),
                config == null ? 0 : config.initialCredits(), config == null ? 0 : config.initialMtu()));
    }
    @Override public InputStream asInputStream(Duration timeout) { return ChannelStreams.input(this, timeout); }
    @Override public OutputStream asOutputStream(WriteMode mode) { return ChannelStreams.output(this, mode); }
    @Override public void close() {
        Desktop.requireOutsideParser();
        handle.close();
    }
}
