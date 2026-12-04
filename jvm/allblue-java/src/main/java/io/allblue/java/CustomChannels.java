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
        boolean hasGatt = driver instanceof CustomGattDriver;
        long token = CustomNative.open(new CustomChannels(driver), endpoint.ownership().ordinal(),
                driver.framing().ordinal(), driver.confirmation().ordinal(), driver.observesSubmission(),
                hasGatt, hasGatt && ((CustomGattDriver)driver).observesMtu());
        return hasGatt ? new NativeBleChannel(token) : new NativeChannel(token);
    }

    private static final class Sink implements CustomDriver.Sink {
        private final long token;
        private boolean detached;
        private int users;
        Sink(long token) { this.token = token; }
        private synchronized boolean acquire() {
            if (detached) return false;
            users++;
            return true;
        }
        private synchronized void release() {
            if (--users == 0 && detached) CustomNative.freeSink(token);
        }
        synchronized void invalidate() {
            detached = true;
            if (users == 0) CustomNative.freeSink(token);
        }
        @Override public void receive(byte[] packet) {
            if (!acquire()) return;
            try { CustomNative.receive(token, Objects.requireNonNull(packet), false); }
            finally { release(); }
        }
        @Override public void receiveFlowControl(byte[] packet) {
            if (!acquire()) return;
            try { CustomNative.receive(token, Objects.requireNonNull(packet), true); }
            finally { release(); }
        }
        @Override public void writeReady() {
            if (!acquire()) return;
            try { CustomNative.ready(token); }
            finally { release(); }
        }
        @Override public void disconnect(DisconnectReason.Kind reason) {
            if (!acquire()) return;
            try { CustomNative.disconnect(token, reason.ordinal() + 1); }
            finally { release(); }
        }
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
    @Override public void detach(long token) {
        if (sink == null) { CustomNative.freeSink(token); return; }
        sink.invalidate();
        driver.detach(sink);
    }
    @Override public int maxPacketSize() { return driver.maxPacketSize(); }
    @Override public boolean ready() { return driver.isWriteReady(); }
    @Override public int write(byte[] packet, long token, int[] progress) {
        Request request = new Request(token, packet.length, progress);
        try { request.progress(driver.writePacket(packet, request), false); return 0; }
        catch (ALLBlueException e) { return e.code(); }
        finally { request.invalidate(); }
    }
    @Override public int readGatt(String characteristic, String service, long timeoutMs, byte[] output) {
        try {
            byte[] data = ((CustomGattDriver)driver).readCharacteristic(characteristic, service,
                    java.time.Duration.ofMillis(timeoutMs));
            if (data.length > output.length) return ErrorCode.PACKET_TOO_BIG;
            System.arraycopy(data, 0, output, 0, data.length);
            return data.length;
        } catch (ALLBlueException e) { return e.code(); }
    }
    @Override public int profile(String[] uuids, int[] options) {
        try {
            BleProfileInfo info = ((CustomGattDriver)driver).profileInfo();
            uuids[0] = info.serviceUuid();
            uuids[1] = info.writeUuid();
            uuids[2] = info.notifyUuid();
            uuids[3] = info.flowUuid();
            options[0] = info.writeWithResponse() ? 1 : 0;
            options[1] = info.writeMode().code();
            return 0;
        } catch (ALLBlueException e) { return e.code(); }
    }
    @Override public int limits(int peerLimit, int[] output) {
        try {
            BleMtu mtu = ((CustomGattDriver)driver).mtu(peerLimit == 0 ? null : peerLimit);
            output[0] = mtu.attMtu() == null ? 0 : mtu.attMtu();
            output[1] = mtu.maxWritePayload() == null ? 0 : mtu.maxWritePayload();
            output[2] = mtu.peerLimit() == null ? 0 : mtu.peerLimit();
            output[3] = mtu.effectivePayload();
            for (int value : output) if (value < 0) return ErrorCode.INVALID_ARGUMENT;
            return 0;
        } catch (ALLBlueException e) { return e.code(); }
    }
    @Override public int close() {
        try { driver.close(); return 0; }
        catch (ALLBlueException e) { return e.code(); }
    }
}
