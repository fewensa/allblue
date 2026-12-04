package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.CustomEndpoint;
import java.time.Duration;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.*;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(10)
class CustomDriverTest {
    private static final Duration TIMEOUT = Duration.ofSeconds(2);
    static class Echo implements CustomDriver {
        volatile Sink sink;
        int detaches, closes;
        int packetSize = 3;
        @Override public void attach(Sink value) { sink = value; }
        @Override public void detach(Sink value) { assertSame(sink, value); detaches++; }
        @Override public int maxPacketSize() { return packetSize; }
        @Override public boolean observesSubmission() { return true; }
        @Override public int writePacket(byte[] packet, Write write) {
            write.submitted();
            sink.receive(packet);
            return packet.length;
        }
        @Override public void close() { closes++; }
    }

    @Test void borrowedStreamsDetachAndOldSinksCannotReachNewConnections() {
        for (Transport transport : new Transport[]{Transport.CLASSIC, Transport.USB, Transport.NET, Transport.SERIAL}) {
            Echo driver = new Echo() { @Override public Transport transport() { return transport; } };
            CustomEndpoint endpoint = new CustomEndpoint(driver);
            CustomDriver.Sink old;
            try (ALLBlueChannel first = ALLBlue.open(endpoint)) {
                assertFalse(first instanceof BleChannel);
                first.write(new byte[]{1,2,3,4,5});
                assertArrayEquals(new byte[]{1,2,3,4,5}, first.readExact(5, TIMEOUT));
                old = driver.sink;
            }
            try (ALLBlueChannel second = ALLBlue.open(endpoint)) {
                old.receive(new byte[]{99});
                old.disconnect(DisconnectReason.Kind.TRANSPORT_ERROR);
                driver.sink.receive(new byte[]{6});
                assertArrayEquals(new byte[]{6}, second.readExact(1, TIMEOUT));
                driver.sink.disconnect(DisconnectReason.Kind.PEER_CLOSED);
                assertEquals(DisconnectReason.Kind.PEER_CLOSED, second.disconnectReason().kind());
            }
            assertEquals(2, driver.detaches);
            assertEquals(0, driver.closes);
        }
    }

    @Test void ownershipStartsAtAttachEvenWhenItFails() {
        for (CustomEndpoint.Ownership ownership : CustomEndpoint.Ownership.values()) {
            Echo driver = new Echo() {
                @Override public void attach(Sink s) { super.attach(s); throw new ALLBlueException.Permission("denied"); }
            };
            assertThrows(ALLBlueException.Permission.class, () -> ALLBlue.open(new CustomEndpoint(driver, ownership)));
            assertEquals(1, driver.detaches);
            assertEquals(ownership == CustomEndpoint.Ownership.TRANSFERRED ? 1 : 0, driver.closes);
            driver.sink.receive(new byte[]{1});
        }
    }

    @Test void transferredDatagramsKeepPacketBoundariesAndCloseOnce() throws Exception {
        Echo udp = new Echo() {
            @Override public Framing framing() { return Framing.DATAGRAM; }
            @Override public WriteReport.Confirmation confirmation() { return WriteReport.Confirmation.OS_ACCEPTED; }
        };
        BlockingQueue<byte[]> packets = new LinkedBlockingQueue<>();
        try (ALLBlueChannel ch = ALLBlue.open(new CustomEndpoint(udp, CustomEndpoint.Ownership.TRANSFERRED));
             WatchSubscription sub = ch.watch(packets::add)) {
            AtomicInteger calls = new AtomicInteger();
            WriteReport r = ch.writeReport(new byte[]{1,2}, calls::incrementAndGet);
            assertEquals(1, calls.get());
            assertEquals(WriteReport.Confirmation.OS_ACCEPTED, r.confirmation());
            ch.write(new byte[]{3});
            assertArrayEquals(new byte[]{1,2}, packets.poll(2, TimeUnit.SECONDS));
            assertArrayEquals(new byte[]{3}, packets.poll(2, TimeUnit.SECONDS));
            assertThrows(ALLBlueException.PacketTooBig.class, () -> ch.write(new byte[4]));
            sub.close();
            ch.close();
        }
        assertEquals(1, udp.detaches);
        assertEquals(1, udp.closes);
    }

    @Test void vendorGattAdapterUsesNativeTypedReadProfileAndMtuWatch() throws Exception {
        class VendorGatt extends Echo implements CustomGattDriver {
            volatile int att = 23;
            @Override public byte[] readCharacteristic(String characteristic, String service, Duration timeout) {
                if (service != null && !service.startsWith("0000ff00")) throw new ALLBlueException.NotFound("service");
                assertTrue(characteristic.startsWith("0000ff02"));
                assertEquals(TIMEOUT, timeout);
                return new byte[512];
            }
            @Override public BleProfileInfo profileInfo() {
                return new BleProfileInfo("ff00", "ff01", "ff02", null, true, WriteMode.CHUNKED);
            }
            @Override public BleMtu mtu(Integer peer) { return new BleMtu(att, null, peer, att - 3); }
            @Override public boolean observesMtu() { return true; }
        }
        VendorGatt driver = new VendorGatt();
        try (BleChannel ch = (BleChannel) ALLBlue.open(new CustomEndpoint(driver))) {
            assertEquals(512, ch.readCharacteristic("ff02", null, TIMEOUT).length);
            assertEquals(512, ch.readCharacteristic("ff02", "ff00", TIMEOUT).length);
            assertThrows(ALLBlueException.NotFound.class, () -> ch.readCharacteristic("ff02", "ff01", TIMEOUT));
            assertTrue(ch.profileInfo().writeWithResponse());
            assertEquals("0000ff00-0000-1000-8000-00805f9b34fb", ch.profileInfo().serviceUuid());
            assertNull(ch.profileInfo().flowUuid());
            driver.sink.receiveFlowControl(new byte[]{2, 32, 0});
            assertEquals(Integer.valueOf(32), ch.mtu().peerLimit());
            assertEquals(20, ch.mtu().effectivePayload());
            BlockingQueue<BleMtu> events = new LinkedBlockingQueue<>();
            try (WatchSubscription sub = ch.watchMtu(events::add)) {
                assertEquals(Integer.valueOf(23), events.poll(2, TimeUnit.SECONDS).attMtu());
                driver.att = 247;
                assertEquals(244, events.poll(2, TimeUnit.SECONDS).effectivePayload());
            }
        }
    }

    @Test void pendingDriverWriteSeesCancellationAndRetiresBorrowedRequest() throws Exception {
        CountDownLatch started = new CountDownLatch(1);
        CustomDriver.Write[] saved = new CustomDriver.Write[1];
        Echo driver = new Echo() {
            @Override public int writePacket(byte[] packet, Write write) {
                if (packet[0] == 4) return super.writePacket(packet, write);
                saved[0] = write;
                write.submitted();
                started.countDown();
                while (!write.isCancelled()) java.util.concurrent.locks.LockSupport.parkNanos(100000);
                write.progress(1, true);
                throw new ALLBlueException.Cancelled("External operation cancelled");
            }
        };
        try (ALLBlueChannel ch = ALLBlue.open(new CustomEndpoint(driver))) {
            CompletableFuture<WriteReport> result = CompletableFuture.supplyAsync(() -> ch.writeReport(new byte[]{1,2}, null));
            assertTrue(started.await(2, TimeUnit.SECONDS));
            ch.cancelWrites();
            WriteReport r = result.get(2, TimeUnit.SECONDS);
            assertEquals(WriteReport.Outcome.CANCELLED, r.outcome());
            assertEquals(1, r.confirmedBytes());
            assertTrue(saved[0].isCancelled());
            saved[0].submitted();
            ch.write(new byte[]{4});
            assertArrayEquals(new byte[]{4}, ch.readExact(1, TIMEOUT));
        }
    }
}
