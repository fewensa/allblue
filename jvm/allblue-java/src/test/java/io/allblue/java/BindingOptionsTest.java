package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.*;
import static org.junit.jupiter.api.Assertions.*;

class BindingOptionsTest {
    @Test @EnabledOnOs(OS.LINUX)
    void bothBorrowedDescriptorsReachTheNativeUsbfsBackend() {
        // This descriptor is outside the process limit. Only the borrowed-FD backend duplicates it.
        int fd = Integer.MAX_VALUE;
        UsbEndpoint usb = UsbEndpoint.builder(1, 2).androidFd(fd).deviceName("usb:1")
                .interfaceNumber(1).endpointIn(0x81).endpointOut(2)
                .zeroLengthInPolicy(ZeroLengthInPolicy.EMIT_EMPTY_PACKET).build();
        SerialEndpoint serial = SerialEndpoint.builder("").androidFd(fd).deviceName("/dev/bus/usb/001/001").build();
        assertEquals(fd, usb.androidFd());
        assertEquals(fd, serial.androidFd());
        assertEquals(1, usb.interfaceNumber());
        assertEquals(0x81, usb.inEndpoint());
        assertEquals(2, usb.outEndpoint());
        for (Endpoint endpoint : new Endpoint[]{usb, serial}) {
            ALLBlueException failure = assertThrows(ALLBlueException.Io.class, () -> ALLBlue.open(endpoint));
            assertTrue(failure.getMessage().contains("os error 9"), failure.getMessage());
        }
    }

    @Test void cancelledAssociationUsesNativeCancellationStatus() {
        try (WifiHotspot.Cancellation token = new WifiHotspot.Cancellation()) {
            token.cancelConnect();
            WifiHotspotConfig config = new WifiHotspotConfig("example", SsidMatch.EXACT, null,
                    WifiSecurity.OPEN, true, java.time.Duration.ofSeconds(30));
            assertEquals(-11, assertThrows(ALLBlueException.Cancelled.class, () -> WifiHotspot.connect(config, token)).code());
        }
    }

    @Test void mapsCancellationAndUnsupportedSecurity() {
        assertEquals(-11, ErrorCode.CANCELLED);
        assertInstanceOf(ALLBlueException.Cancelled.class, ALLBlueException.fromStatus(-11, "cancelled"));
        assertInstanceOf(ALLBlueException.Timeout.class, ALLBlueException.fromStatus(-4, "expired"));
        assertInstanceOf(ALLBlueException.Disconnected.class, ALLBlueException.fromStatus(-5, "closed"));
        assertEquals(WifiSecurity.UNSUPPORTED, WifiSecurity.values()[3]);
        WifiHotspotConfig config = new WifiHotspotConfig("example", SsidMatch.EXACT, null,
                WifiSecurity.UNSUPPORTED, true, java.time.Duration.ofSeconds(2));
        assertThrows(ALLBlueException.Unsupported.class, () -> WifiHotspot.connect(config));
    }

    @Test void perWriteOptionsAndFlowPacketReachNative() throws Exception {
        assertEquals(BleServiceSelectionOrder.AUTO, BleEndpoint.builder("peer").build().serviceSelectionOrder());
        assertEquals(BleServiceSelectionOrder.DECLARATION_ORDER, BleEndpoint.builder("peer")
                .serviceSelectionOrder(BleServiceSelectionOrder.DECLARATION_ORDER).build().serviceSelectionOrder());
        BlockingQueue<ALLBluePacket> frames = new LinkedBlockingQueue<>();
        try (NativeChannel channel = NativeChannel.loopback(); WatchSubscription watch = channel.watchPackets(frames::add)) {
            for (boolean response : new boolean[]{true, false}) {
                assertThrows(ALLBlueException.InvalidArgument.class,
                        () -> channel.write(new byte[]{1}, WriteMode.DEFAULT, response, "invalid-uuid"));
            }
            channel.pushFlow(new byte[]{1, 2});
            channel.write(new byte[]{3});
            assertEquals(PacketKind.FLOW_CONTROL, frames.poll(2, TimeUnit.SECONDS).kind());
            assertEquals(PacketKind.DATA, frames.poll(2, TimeUnit.SECONDS).kind());
            assertArrayEquals(new byte[]{3}, channel.tryRead(16));
        }
    }
}
