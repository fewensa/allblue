package contract;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import io.allblue.java.ALLBlue;
import java.time.Duration;
import java.util.Arrays;
import java.util.List;

/** Java 8 consumer for the private BlueZ D-Bus provider. No native handles or fixture-only JNI. */
public final class BluezConsumer {
    private BluezConsumer() {}
    static String id(List<ALLBlueDevice> devices, String suffix) {
        return devices.stream().map(ALLBlueDevice::id).filter(id -> id.endsWith(suffix)).findFirst().get();
    }
    static void verifyAdvertisement(List<ALLBlueDevice> devices) {
        ALLBlueDevice sensor = devices.stream().filter(d -> d.id().endsWith("FF")).findFirst().get();
        BleDetail detail = (BleDetail) sensor.detail();
        if (!"Stored sensor".equals(sensor.name()) || !"Tag 17".equals(detail.localName())
                || !Arrays.equals(new byte[]{0, 100}, detail.serviceData().get("180f")))
            throw new AssertionError("Unexpected device text or advertisement bytes");
    }
    static BleEndpoint paced(String id) {
        return BleEndpoint.builder(id).preferredMtu(247).interChunkDelay(Duration.ofMillis(8))
                .profileCandidates(Arrays.asList(
                    new BleProfileCandidate(BleUuidMatch.exact("ff00"), BleUuidMatch.exact("ff02"),
                            BleUuidMatch.exact("ff01"), BleUuidMatch.exact("ff03")),
                    new BleProfileCandidate(BleUuidMatch.prefix("0000fff0-"), BleUuidMatch.pattern("0000fff1-*"),
                            BleUuidMatch.exact("fff2"), null))).build();
    }
    static BleEndpoint printer(String id, boolean fallback) {
        return BleEndpoint.builder(id).profile(BleProfile.IVT_FF00).writeMode(WriteMode.IVT_FF03)
                .writeStallTimeout(Duration.ofMillis(100)).ivtFallbackOnCreditTimeout(fallback).build();
    }
    static byte[] ramp(int first, int size) {
        byte[] bytes = new byte[size];
        for (int i = 0; i < size; i++) bytes[i] = (byte)(first + i);
        return bytes;
    }
    static void partial(WriteReport report) {
        if (report.outcome() != WriteReport.Outcome.FAILURE || !(report.error() instanceof ALLBlueException.Timeout)
                || report.confirmedBytes() != 11 || report.unsubmittedBytes() != 14)
            throw new AssertionError("Expected one confirmed 11-byte packet and 14 unsent bytes");
    }
    public static void main(String[] args) {
        List<ALLBlueDevice> devices = ALLBlue.devices(Transport.BLE);
        verifyAdvertisement(devices);
        try (BleChannel ch = ALLBlue.open(paced(id(devices, "FF")))) {
            if (!ch.profileInfo().writeWithResponse()) throw new AssertionError("Expected a response write");
            byte[] value = ch.readCharacteristic("fff3", "fff0", Duration.ofSeconds(2));
            if (value.length != 512 || value[511] != (byte)255) throw new AssertionError("Long read truncated");
            ch.write(ramp(0, 42));
        }
        String id = id(devices, "01");
        try (BleChannel ch = ALLBlue.open(printer(id, false))) {
            byte[] job = ramp(0, 25);
            try { ch.write(job); throw new AssertionError("Expected zero initial credits"); }
            catch (ALLBlueException.Timeout expected) { /* Provider verifies no uncredited bytes. */ }
            ch.readCharacteristic("ff05"); // One credit, 11-byte peer limit.
            partial(ch.writeReport(job, null));
            ch.readCharacteristic("ff04"); // Replenish credits for the unsent suffix.
            ch.write(job, 11, 14, WriteMode.DEFAULT);
            if (!Integer.valueOf(11).equals(ch.mtu().peerLimit())) throw new AssertionError("Missing peer limit");
        }
        try (BleChannel ch = ALLBlue.open(printer(id, true))) {
            ch.readCharacteristic("ff05");
            ch.write(ramp(128, 25)); // Provider checks the exact prefix and fallback suffix.
        }
    }
}
