package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.ClassicEndpoint;
import java.time.Duration;
import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assumptions.assumeFalse;

class ClassicAccessoryTest {
    @Test void desktopPickerReportsUnsupported() {
        assumeFalse(System.getenv("ALLBLUE_MFI_FIXTURE") != null);
        assertThrows(ALLBlueException.Unsupported.class, ALLBlueClassic::showAccessoryPicker);
    }

    @Test void nonAppleHostsReportUnavailableAccessoryEvents() {
        assumeFalse(System.getenv("ALLBLUE_MFI_FIXTURE") != null || System.getProperty("os.name").startsWith("Mac"));
        assertThrows(ALLBlueException.Unsupported.class, ALLBlueClassic::watchAccessories);
    }

    @Test void fixturePreservesPickerOutcomeAndSelectedAccessory() {
        assumeTrue(System.getenv("ALLBLUE_MFI_FIXTURE") != null);
        try (ALLBlueClassic.AccessoryWatcher watch = ALLBlueClassic.watchAccessories()) {
            ALLBlueClassic.AccessoryEvent attached = watch.next(true);
            assertTrue(attached.attached);
            assertThrows(ALLBlueException.Cancelled.class, ALLBlueClassic::showAccessoryPicker);
            ALLBlueClassic.showAccessoryPicker();
            ALLBlueDevice peer = ALLBlue.devices(Transport.CLASSIC).get(0);
            assertEquals(attached.device.id(), peer.id());
            String protocol = ((ClassicDetail) peer.detail()).serviceUuids().get(0);
            try (ALLBlueChannel channel = ALLBlue.open(ClassicEndpoint.builder(peer.id()).mfiProtocol(protocol).build())) {
                channel.write(new byte[]{65});
                assertArrayEquals(new byte[]{65}, channel.readExact(1, Duration.ofSeconds(1)));
            }
            ALLBlueClassic.AccessoryEvent removed = watch.next(false);
            assertFalse(removed.attached);
            assertEquals(peer.id(), removed.device.id());
        }
        try (ALLBlueClassic.AccessoryWatcher second = ALLBlueClassic.watchAccessories()) {
            assertTrue(second.next(false).attached);
        }
    }
}
