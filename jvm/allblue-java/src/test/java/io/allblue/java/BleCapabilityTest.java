package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import java.time.Duration;
import java.util.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class BleCapabilityTest {
    @Test void orderedPortableOptionsAndLegacyDefaults() {
        BleEndpoint defaults = BleEndpoint.builder("sensor").build();
        assertNull(defaults.preferredMtu());
        assertFalse(defaults.ivtFallbackOnCreditTimeout());
        assertEquals(Duration.ZERO, defaults.writeStallTimeout());
        assertEquals(Duration.ZERO, defaults.interChunkDelay());
        assertTrue(defaults.profileCandidates().isEmpty());
        List<BleProfileCandidate> ordered = new ArrayList<>();
        ordered.add(new BleProfileCandidate(BleUuidMatch.exact("FF00"), BleUuidMatch.exact("FF02"),
                BleUuidMatch.exact("FF01"), BleUuidMatch.exact("FF03")));
        ordered.add(new BleProfileCandidate(BleUuidMatch.prefix("0000fff0-"), BleUuidMatch.pattern("*fff1*"),
                null, null));
        BleEndpoint configured = BleEndpoint.builder("sensor").preferredMtu(247).profileCandidates(ordered)
                .writeStallTimeout(Duration.ofMillis(120)).ivtFallbackOnCreditTimeout(true)
                .interChunkDelay(Duration.ofMillis(8)).build();
        ordered.clear();
        assertEquals(2, configured.profileCandidates().size());
        assertEquals(BleUuidMatch.Kind.PREFIX, configured.profileCandidates().get(1).service().kind());
        assertEquals(Duration.ofMillis(8), configured.interChunkDelay());
        assertThrows(IllegalArgumentException.class, () -> BleEndpoint.builder("x").preferredMtu(518).build());
        assertThrows(IllegalArgumentException.class, () -> BleEndpoint.builder("x")
                .writeStallTimeout(Duration.ofMillis(-1)).build());
    }
    @Test void ordinaryChannelsDoNotExposeBleCapability() {
        try (ALLBlueChannel raw = NativeChannel.loopback()) { assertFalse(raw instanceof BleChannel); }
    }
}
