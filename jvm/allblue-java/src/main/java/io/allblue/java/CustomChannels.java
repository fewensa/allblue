package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.CustomEndpoint;
import io.allblue.jni.CustomNative;
import java.util.Objects;

final class CustomChannels implements CustomNative.Adapter {
    private final CustomDriver driver;
    private Sink sink;

    private CustomChannels(CustomDriver driver) { this.driver = driver; }
    static ALLBlueChannel open(CustomEndpoint endpoint) {
        CustomDriver driver = endpoint.driver();
        long token = CustomNative.open(new CustomChannels(driver), endpoint.ownership().ordinal(),
                driver.framing().ordinal(), driver.confirmation().ordinal(), driver.observesSubmission());
        return new NativeChannel(token);
    }

    private static final class Sink implements CustomDriver.Sink {
        private long token;
        Sink(long token) { this.token = token; }
        @Override public synchronized void receive(byte[] packet) {
            if (token != 0) CustomNative.receive(token, Objects.requireNonNull(packet));
        }
        @Override public synchronized void writeReady() { if (token != 0) CustomNative.ready(token); }
        @Override public synchronized void disconnect(DisconnectReason.Kind reason) {
            if (token != 0) CustomNative.disconnect(token, reason.ordinal() + 1);
        }
        synchronized void invalidate() { token = 0; }
    }

    private static final class Request implements CustomDriver.Write {
        private long token;
        private final int length;
        private final int[] progress;
        Request(long token, int length, int[] progress) {
            this.token = token;
            this.length = length;
            this.progress = progress;
        }
        @Override public synchronized boolean isCancelled() { return token == 0 || CustomNative.cancelled(token); }
        @Override public synchronized void submitted() { if (token != 0) CustomNative.submitted(token); }
        @Override public synchronized void progress(int count, boolean unknown) {
            if (token == 0) return;
            if (count < 0 || count > length) throw new ALLBlueException.InvalidArgument("Invalid confirmed prefix");
            progress[0] = count;
            progress[1] = unknown ? 1 : 0;
        }
        synchronized void invalidate() { token = 0; }
    }

    @Override public int attach(long token) {
        sink = new Sink(token);
        try { driver.attach(sink); return 0; }
        catch (ALLBlueException e) { return e.code(); }
    }
    @Override public void detach() {
        if (sink != null) {
            sink.invalidate();
            driver.detach(sink);
        }
    }
    @Override public int maxPacketSize() { return driver.maxPacketSize(); }
    @Override public boolean ready() { return driver.isWriteReady(); }
    @Override public int write(byte[] packet, long token, int[] progress) {
        Request request = new Request(token, packet.length, progress);
        try { request.progress(driver.writePacket(packet, request), false); return 0; }
        catch (ALLBlueException e) { return e.code(); }
        finally { request.invalidate(); }
    }
    @Override public int close() {
        try { driver.close(); return 0; }
        catch (ALLBlueException e) { return e.code(); }
    }
}
