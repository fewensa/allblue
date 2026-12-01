package io.allblue.java;

import io.allblue.core.*;
import java.nio.*;
import java.time.Duration;
import java.util.Arrays;
import org.junit.jupiter.api.*;
import static org.junit.jupiter.api.Assertions.*;

class ChannelOverloadsTest {
    static final Duration WAIT = Duration.ofSeconds(2);
    static final byte[] DATA = {0, 42, -1};
    NativeChannel ch;
    @BeforeEach void open() { ch = NativeChannel.loopback(); }
    @AfterEach void close() { ch.close(); }

    private static ByteBuffer window(boolean direct) {
        ByteBuffer backing = direct ? ByteBuffer.allocateDirect(12) : ByteBuffer.allocate(12);
        backing.position(2).limit(10);
        ByteBuffer buffer = backing.slice();
        buffer.position(1).limit(4);
        return buffer;
    }
    private void echoed() { assertArrayEquals(DATA, ch.readExact(3, WAIT)); }

    @Test void allArrayWrites() {
        ch.write(DATA); echoed();
        ch.write(DATA, WriteMode.SINGLE_PACKET); echoed();
        byte[] source = {9, 0, 42, -1, 8};
        ch.write(source, 1, 3, WriteMode.CHUNKED); echoed();
        ch.writeAsync(DATA).join(); echoed();
        ch.writeAsync(DATA, WriteMode.DEFAULT).join(); echoed();
        ch.writeAsync(source, 1, 3, WriteMode.DEFAULT).join(); echoed();
    }

    @Test void allBufferWritesAdvanceSlicesAndReadOnlyViews() {
        for (boolean direct : new boolean[]{false, true}) {
            for (boolean readOnly : new boolean[]{false, true}) {
                ByteBuffer source = window(direct);
                source.put(DATA);
                ByteBuffer b = readOnly ? source.asReadOnlyBuffer() : source;
                for (int variant = 0; variant < 4; variant++) {
                    b.position(1);
                    switch (variant) {
                        case 0: ch.write(b); break;
                        case 1: ch.write(b, WriteMode.CHUNKED); break;
                        case 2: ch.writeAsync(b).join(); break;
                        default: ch.writeAsync(b, WriteMode.CHUNKED).join();
                    }
                    assertEquals(4, b.position());
                    echoed();
                }
            }
        }
    }

    @Test void allAllocatedReadsAndArraySlices() {
        ch.write(DATA); assertArrayEquals(DATA, ch.read(10, WAIT));
        ch.write(DATA); assertArrayEquals(DATA, ch.readAsync(10, WAIT).join());
        ch.write(DATA); echoed();
        ch.write(DATA); assertArrayEquals(DATA, ch.readExactAsync(3, WAIT).join());
        ch.write(DATA); assertArrayEquals(DATA, ch.tryRead(10));
        for (int variant = 0; variant < 5; variant++) {
            byte[] dst = {9, 9, 9, 9, 9};
            ch.write(DATA);
            switch (variant) {
                case 0: assertEquals(3, ch.read(dst, 1, 3, WAIT)); break;
                case 1: assertEquals(3, ch.readAsync(dst, 1, 3, WAIT).join()); break;
                case 2: ch.readExact(dst, 1, 3, WAIT); break;
                case 3: ch.readExactAsync(dst, 1, 3, WAIT).join(); break;
                default: assertEquals(3, ch.tryRead(dst, 1, 3));
            }
            assertArrayEquals(new byte[]{9, 0, 42, -1, 9}, dst);
        }
    }

    @Test void allBufferReadsAdvanceOnlyTransferredPrefix() {
        for (boolean direct : new boolean[]{false, true}) {
            for (int variant = 0; variant < 5; variant++) {
                ByteBuffer dst = window(direct);
                ch.write(DATA);
                if (variant < 2 || variant == 4) dst.limit(6);
                switch (variant) {
                    case 0: assertEquals(3, ch.read(dst, WAIT)); break;
                    case 1: assertEquals(3, ch.readAsync(dst, WAIT).join()); break;
                    case 2: ch.readExact(dst, WAIT); break;
                    case 3: ch.readExactAsync(dst, WAIT).join(); break;
                    default: assertEquals(3, ch.tryRead(dst));
                }
                assertEquals(4, dst.position());
                assertEquals(0, ch.tryRead(dst));
                assertEquals(4, dst.position());
                dst.clear();
                byte[] result = new byte[8];
                dst.get(result);
                assertArrayEquals(new byte[]{0, 0, 42, -1, 0, 0, 0, 0}, result);
            }
        }
    }

    @Test void rejectedRangesPreserveBufferAndData() {
        assertThrows(IndexOutOfBoundsException.class, () -> ch.write(DATA, 2, 2, WriteMode.DEFAULT));
        for (boolean direct : new boolean[]{false, true}) {
            ByteBuffer dst = window(direct).asReadOnlyBuffer();
            ch.write(DATA);
            assertThrows(ReadOnlyBufferException.class, () -> ch.read(dst, WAIT));
            assertEquals(1, dst.position());
            echoed();
            ByteBuffer oversize = direct ? ByteBuffer.allocateDirect(100) : ByteBuffer.allocate(100);
            assertThrows(ALLBlueException.PacketTooBig.class, () -> ch.write(oversize, WriteMode.SINGLE_PACKET));
            assertEquals(0, oversize.position());
        }
        byte[] large = new byte[5000];
        Arrays.fill(large, (byte)0xfd);
        ch.write(large, WriteMode.CHUNKED);
        assertArrayEquals(large, ch.readExact(large.length, WAIT));
    }
}
