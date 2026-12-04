package io.allblue.kotlin

import io.allblue.core.ALLBlueChannel
import io.allblue.core.ALLBlueDevice
import io.allblue.core.ALLBlueException
import io.allblue.core.BleDetail
import io.allblue.core.BleProfile
import io.allblue.core.ConnectionState
import io.allblue.core.FlowDecision
import io.allblue.core.Transport
import io.allblue.core.WatchSubscription
import io.allblue.core.WriteMode
import io.allblue.core.endpoint.Endpoint
import io.allblue.core.endpoint.SerialEndpoint
import io.allblue.core.endpoint.UsbEndpoint
import io.allblue.java.TestLoopback
import java.nio.ByteBuffer
import java.util.Random
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import java.util.function.Consumer
import java.util.function.Predicate
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.Timeout

@Timeout(20)
class ChannelFlowTest {

    @AfterEach
    fun resetEntrypoint() {
        ALLBlue.resetForTesting()
    }

    @Test
    fun tcpMetadataUsesObservedPeer() = runTest {
        java.net.ServerSocket(0, 1, java.net.InetAddress.getByName("127.0.0.1")).use { server ->
            val endpoint = io.allblue.core.endpoint.TcpEndpoint.builder("127.0.0.1", server.localPort).build()
            ALLBlue.open(endpoint).use { channel ->
                server.accept().use { peer ->
                    assertEquals(peer.port, channel.netInfo()?.localPort())
                    assertEquals(peer.localPort, channel.netInfo()?.remotePort())
                }
            }
        }
    }

    @Test
    fun writeIsAdmittedBeforeDispatcherRuns() = kotlinx.coroutines.runBlocking {
        val tasks = java.util.concurrent.LinkedBlockingQueue<Runnable>()
        val dispatcher = object : kotlinx.coroutines.CoroutineDispatcher() {
            override fun dispatch(context: kotlin.coroutines.CoroutineContext, block: Runnable) { tasks.add(block) }
        }
        TestLoopback.open().use { raw ->
            val ch = raw.asCoroutines(dispatcher)
            val queued = async(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) { ch.writeReport(byteArrayOf(1)) }
            ch.cancelWrites()
            val later = async(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) { ch.write(byteArrayOf(2)) }
            tasks.remove().run()
            tasks.remove().run()
            assertEquals(io.allblue.core.WriteReport.Outcome.CANCELLED, queued.await().outcome())
            later.await()
            assertArrayEquals(byteArrayOf(2), raw.readExact(1, java.time.Duration.ofSeconds(2)))
        }
    }

    @Test
    fun writeReportRetainsBackendCapabilities() = runTest {
        TestLoopback.open().asCoroutines().use { ch ->
            ch.cancelWrites()
            val report = ch.writeReport(byteArrayOf(1, 2)) { error("Unobserved submission") }
            assertEquals(io.allblue.core.WriteReport.Outcome.SUCCESS, report.outcome())
            assertEquals(2L, report.confirmedBytes())
            assertEquals(false, report.observesSubmission())
        }
    }

    @Test
    fun terminalReasonSurvivesClose() = runTest {
        val ch = TestLoopback.open().asCoroutines()
        assertEquals(null, ch.disconnectReason)
        ch.close()
        assertEquals(ConnectionState.DISCONNECTED, ch.state)
        assertEquals(io.allblue.core.DisconnectReason.Kind.LOCAL_CLOSE, ch.disconnectReason?.kind())
    }

    @Test
    fun cancelPendingRead() = kotlinx.coroutines.runBlocking {
        val raw = TestLoopback.open()
        val entered = java.util.concurrent.CountDownLatch(1)
        val tracked = object : ALLBlueChannel by raw {
            override fun read(maxBytes: Int, timeout: java.time.Duration): ByteArray {
                entered.countDown()
                return raw.read(maxBytes, timeout)
            }
        }
        tracked.asCoroutines().use { ch ->
            val reader = launch(Dispatchers.Default) { ch.read(1, 5.seconds) }
            assertTrue(entered.await(2, java.util.concurrent.TimeUnit.SECONDS))
            withTimeout(2000) { reader.cancelAndJoin() }
            assertTrue(reader.isCancelled)
        }
    }

    @Test
    fun symmetricByteArraySliceAndByteBufferSuspendOverloads() = runTest {
        TestLoopback.open().asCoroutines().use { ch ->
            assertEquals(ConnectionState.CONNECTED, ch.state)
            assertEquals(64, ch.maxPacketSize)

            val payload = byteArrayOf(0x00, 0x2A, 0x7F, 0xFF.toByte())

            // ByteArray write + read + readExact + tryRead
            ch.write(payload)
            assertArrayEquals(payload, ch.read(maxBytes = 16, timeout = 2.seconds))

            ch.write(payload, WriteMode.SINGLE_PACKET)
            assertArrayEquals(payload, ch.readExact(length = payload.size, timeout = 2.seconds))

            // (ByteArray, Int, Int) slice write + read + readExact + tryRead
            val padded = byteArrayOf(0x11, 0x00, 0x2A, 0x7F, 0xFF.toByte(), 0x22)
            ch.write(padded, offset = 1, length = 4, mode = WriteMode.CHUNKED)
            val dst = ByteArray(6) { 0x55 }
            assertEquals(4, ch.read(dst, offset = 1, length = 4, timeout = 2.seconds))
            assertArrayEquals(byteArrayOf(0x55, 0x00, 0x2A, 0x7F, 0xFF.toByte(), 0x55), dst)

            ch.write(padded, offset = 1, length = 4)
            val exactDst = ByteArray(6) { 0x66 }
            ch.readExact(exactDst, offset = 1, length = 4, timeout = 2.seconds)
            assertArrayEquals(byteArrayOf(0x66, 0x00, 0x2A, 0x7F, 0xFF.toByte(), 0x66), exactDst)

            ch.write(payload)
            assertArrayEquals(payload, ch.tryRead(maxBytes = 16))
            assertEquals(0, ch.tryRead(maxBytes = 16).size)

            ch.write(payload)
            val tryDst = ByteArray(6) { 0x77 }
            assertEquals(4, ch.tryRead(tryDst, offset = 1, length = 4))
            assertArrayEquals(byteArrayOf(0x77, 0x00, 0x2A, 0x7F, 0xFF.toByte(), 0x77), tryDst)

            // Heap and Direct ByteBuffer write + read + readExact + tryRead with position advancement
            for (direct in listOf(false, true)) {
                val src = if (direct) ByteBuffer.allocateDirect(8) else ByteBuffer.allocate(8)
                src.position(2).limit(6)
                src.put(payload)
                src.position(2)

                ch.write(src, WriteMode.DEFAULT)
                assertEquals(6, src.position())

                val readBuf = if (direct) ByteBuffer.allocateDirect(8) else ByteBuffer.allocate(8)
                readBuf.position(1).limit(7)
                assertEquals(4, ch.read(readBuf, timeout = 2.seconds))
                assertEquals(5, readBuf.position())
                val actualRead = ByteArray(4)
                readBuf.position(1)
                readBuf.get(actualRead)
                assertArrayEquals(payload, actualRead)

                src.position(2)
                ch.write(src, WriteMode.CHUNKED)
                val exactBuf = if (direct) ByteBuffer.allocateDirect(8) else ByteBuffer.allocate(8)
                exactBuf.position(2).limit(6)
                ch.readExact(exactBuf, timeout = 2.seconds)
                assertEquals(6, exactBuf.position())
                val actualExact = ByteArray(4)
                exactBuf.position(2)
                exactBuf.get(actualExact)
                assertArrayEquals(payload, actualExact)

                src.position(2)
                ch.write(src)
                val tryBuf = if (direct) ByteBuffer.allocateDirect(8) else ByteBuffer.allocate(8)
                tryBuf.position(1).limit(7)
                assertEquals(4, ch.tryRead(tryBuf))
                assertEquals(5, tryBuf.position())
                assertEquals(0, ch.tryRead(tryBuf))
            }
        }
    }

    @Test
    fun packetFlowKeepsEchoesSeparate() = runTest {
        TestLoopback.open().asCoroutines().use { ch ->
            val received = async { ch.watchPackets().take(2).toList() }
            testScheduler.runCurrent()
            ch.write(byteArrayOf(1, 2))
            ch.write(byteArrayOf(3, 4, 5))
            val packets = received.await()
            assertArrayEquals(byteArrayOf(1, 2), packets[0].data())
            assertArrayEquals(byteArrayOf(3, 4, 5), packets[1].data())
        }
    }

    @Test
    fun broadcastTeeWatchAndClearReadBufferAndReadExactDoNotStealBytes() = runTest {
        val raw = TestLoopback.open()
        val dataCancels = AtomicInteger(0)
        val tracked = TrackingChannel(raw, dataCancels, AtomicInteger(0))

        tracked.asCoroutines().use { ch ->
            val firstWatcher = async(Dispatchers.Default) {
                ch.watch().take(3).toList()
            }
            val secondWatcher = async(Dispatchers.Default) {
                ch.watch().take(3).toList()
            }

            // Wait deterministically until both native watch subscriptions are registered.
            val deadline = System.nanoTime() + 2_000_000_000L
            while (tracked.dataWatches.get() < 2 && System.nanoTime() < deadline) {
                Thread.sleep(5)
            }
            assertEquals(2, tracked.dataWatches.get())

            val stale = byteArrayOf(0x07)
            val frame = ByteArray(128).also { Random(42).nextBytes(it) }

            ch.write(stale)
            ch.clearReadBuffer()
            assertEquals(0, ch.tryRead(1).size)

            ch.write(frame, WriteMode.CHUNKED)
            val trackB = ch.readExact(length = 128, timeout = 2.seconds)
            assertArrayEquals(frame, trackB)

            val observedA = kotlinx.coroutines.withContext(Dispatchers.Default) {
                withTimeout(2.seconds) { firstWatcher.await() }
            }
            val observedB = kotlinx.coroutines.withContext(Dispatchers.Default) {
                withTimeout(2.seconds) { secondWatcher.await() }
            }
            for (observed in listOf(observedA, observedB)) {
                assertEquals(3, observed.size)
                assertArrayEquals(stale, observed[0])
                assertArrayEquals(frame.copyOfRange(0, 64), observed[1])
                assertArrayEquals(frame.copyOfRange(64, 128), observed[2])
            }
            assertEquals(2, dataCancels.get())
        }
    }

    @Test
    fun flowCancellationUnwatchesNativeResourcesImmediately() = runTest {
        val raw = TestLoopback.open()
        val dataCancels = AtomicInteger(0)
        val stateCancels = AtomicInteger(0)
        val tracked = TrackingChannel(raw, dataCancels, stateCancels)

        tracked.asCoroutines().use { ch ->
            val dataJob = launch(Dispatchers.Default) {
                ch.watch().collect { }
            }
            val stateJob = launch(Dispatchers.Default) {
                ch.watchState().collect { }
            }
            // The byte flow monitors its terminal error, alongside the explicit state flow.
            val deadline = System.nanoTime() + 2_000_000_000L
            while ((tracked.dataWatches.get() < 1 || tracked.stateWatches.get() < 2)
                && System.nanoTime() < deadline
            ) {
                Thread.sleep(5)
            }
            assertEquals(1, tracked.dataWatches.get())
            assertEquals(2, tracked.stateWatches.get())

            dataJob.cancelAndJoin()
            stateJob.cancelAndJoin()

            assertEquals(1, dataCancels.get())
            assertEquals(2, stateCancels.get())

            // Verify watchState emits DISCONNECTED when channel closes.
            val stateDeferred = async(Dispatchers.Default) {
                ch.watchState().first()
            }
            while (tracked.stateWatches.get() < 3 && System.nanoTime() < deadline) {
                Thread.sleep(5)
            }
            ch.close()
            val terminal = kotlinx.coroutines.withContext(Dispatchers.Default) {
                withTimeout(2.seconds) { stateDeferred.await() }
            }
            assertEquals(ConnectionState.DISCONNECTED, terminal)
            assertEquals(3, stateCancels.get())
        }
    }

    @Test
    fun customFlow1000AndIvtFf03WorkOverRealNativeLoopback() = runTest {
        assertEquals(1000, WriteMode.CUSTOM_FLOW.code())
        assertEquals(1000, BleProfile.CUSTOM.code())

        val raw = TestLoopback.open()
        raw.asCoroutines().use { ch ->
            TestLoopback.pushFlow(raw, byteArrayOf(2, 3, 0))
            TestLoopback.pushFlow(raw, byteArrayOf(1, 2))
            ch.write(ByteArray(5) { it.toByte() }, WriteMode.IVT_FF03)
            assertArrayEquals(ByteArray(5) { it.toByte() }, ch.readExact(5, 2.seconds))

            val parserCalls = AtomicInteger(0)
            ch.setCustomFlow(
                customFlowConfig(initialCredits = 1, initialMtu = 8) { packet ->
                    parserCalls.incrementAndGet()
                    FlowDecision(packet[0].toInt() and 0xFF, 8)
                },
            )
            TestLoopback.pushFlow(raw, byteArrayOf(4))
            val customPayload = ByteArray(16) { (it + 1).toByte() }
            ch.write(customPayload, WriteMode.CUSTOM_FLOW)
            assertArrayEquals(customPayload, ch.readExact(16, 2.seconds))
            assertEquals(1, parserCalls.get())

            ch.setCustomFlow(null)
            assertThrows(ALLBlueException.Unsupported::class.java) {
                raw.write(byteArrayOf(1), WriteMode.CUSTOM_FLOW)
            }
        }
    }

    @Test
    fun entrypointOpenDevicesDiscoverAndCancelStopsScanImmediately() = runTest {
        val sampleDevices = listOf(
            ALLBlueDevice("AA:BB:CC:DD:EE:01", "PRT-Alpha", Transport.BLE, BleDetail(-55, true, 0, byteArrayOf(), listOf())),
            ALLBlueDevice("AA:BB:CC:DD:EE:02", "Other-Sensor", Transport.BLE, BleDetail(-70, true, 0, byteArrayOf(), listOf())),
        )
        val stopCount = AtomicInteger(0)
        val openEndpoints = CopyOnWriteArrayList<Endpoint>()

        ALLBlue.backend = object : ALLBlue.Backend {
            override fun open(endpoint: Endpoint): ALLBlueChannel {
                openEndpoints.add(endpoint)
                return TestLoopback.open()
            }

            override fun devices(
                transport: Transport,
                filter: Predicate<ALLBlueDevice>?,
            ): List<ALLBlueDevice> = sampleDevices.filter { filter == null || filter.test(it) }

            override fun discover(
                transport: Transport,
                filter: Predicate<ALLBlueDevice>?,
                listener: Consumer<ALLBlueDevice>,
            ): WatchSubscription {
                for (dev in sampleDevices) {
                    if (filter == null || filter.test(dev)) {
                        listener.accept(dev)
                    }
                }
                return WatchSubscription { stopCount.incrementAndGet() }
            }
        }

        val printers = ALLBlue.devices(Transport.BLE) { (it.name() ?: "").startsWith("PRT-") }
        assertEquals(1, printers.size)
        assertEquals("AA:BB:CC:DD:EE:01", printers[0].id())

        val discovered = ALLBlue.discover(Transport.BLE) { (it.name() ?: "").startsWith("PRT-") }
            .take(1)
            .toList()
        assertEquals(1, discovered.size)
        assertEquals("PRT-Alpha", discovered[0].name())
        assertEquals(1, stopCount.get())

        val ep: Endpoint = bleEndpoint("AA:BB:CC:DD:EE:01") {
            profile = BleProfile.IVT_FF00
            writeMode = WriteMode.IVT_FF03
            connectTimeout = 5.seconds
        }
        ALLBlue.open(ep).use { ch ->
            ch.write(byteArrayOf(0x1B, 0x40))
            assertArrayEquals(byteArrayOf(0x1B, 0x40), ch.readExact(2, 2.seconds))
        }
        assertEquals(1, openEndpoints.size)

        // Verify use {} still closes native handle on coroutine cancellation.
        var closedRaw: ALLBlueChannel? = null
        val cancelFailure = assertThrows(CancellationException::class.java) {
            kotlinx.coroutines.runBlocking {
                ALLBlue.open(ep).use { ch ->
                    closedRaw = ch.raw
                    throw CancellationException("aborted")
                }
            }
        }
        assertEquals("aborted", cancelFailure.message)
        assertThrows(IllegalStateException::class.java) { closedRaw!!.tryRead(1) }
    }

    @Test
    fun endpointBuildersPopulateAllFields() {
        val ble = bleEndpoint("DC:0D:30:11:22:33") {
            profile = BleProfile.CUSTOM
            serviceUuid = "6e400001-b5a3-f393-e0a9-e50e24dcca9e"
            writeUuid = "6e400002-b5a3-f393-e0a9-e50e24dcca9e"
            notifyUuid = "6e400003-b5a3-f393-e0a9-e50e24dcca9e"
            flowUuid = "6e400004-b5a3-f393-e0a9-e50e24dcca9e"
            writeWithResponse = false
            writeMode = WriteMode.CUSTOM_FLOW
            overrideChunkSize = 180
            connectTimeout = 10.seconds
            ringCapacity = 8192
            customFlow(4, 180) { FlowDecision.NO_CHANGE }
        }
        assertEquals(BleProfile.CUSTOM, ble.profile())
        assertEquals(WriteMode.CUSTOM_FLOW, ble.writeMode())
        assertEquals(0, ble.writeWithResponse())
        assertEquals(180, ble.overrideChunkSize())
        assertEquals(10_000L, ble.connectTimeout().toMillis())
        assertEquals(4, ble.customFlow().initialCredits())

        val classic = classicEndpoint("11:22:33:44:55:66") {
            sppUuid = "00001101-0000-1000-8000-00805f9b34fb"
            rfcommChannel = 17
            secure = false
            connectTimeout = 8.seconds
        }
        assertEquals(17, classic.rfcommChannel())
        assertNull(classicEndpoint("scanner").rfcommChannel())
        assertEquals(false, classic.secure())
        assertEquals(8_000L, classic.connectTimeout().toMillis())

        val usb = usbEndpoint(0x0FE6, 0x811E) {
            interfaceNumber = 0
            backend = UsbEndpoint.Backend.WINUSB
            openTimeout = 3.seconds
        }
        assertEquals(0x0FE6, usb.vid())
        assertEquals(UsbEndpoint.Backend.WINUSB, usb.backend())

        val serial = serialEndpoint("/dev/ttyUSB0") {
            baudRate = 921600
            flowControl = SerialEndpoint.FlowControl.RTS_CTS
        }
        assertEquals(921600, serial.baudRate())
        assertEquals(SerialEndpoint.FlowControl.RTS_CTS, serial.flowControl())
    }

    private class TrackingChannel(
        private val delegate: ALLBlueChannel,
        private val dataCancels: AtomicInteger,
        private val stateCancels: AtomicInteger,
    ) : ALLBlueChannel by delegate {
        val dataWatches = AtomicInteger(0)
        val stateWatches = AtomicInteger(0)

        override fun watch(listener: Consumer<ByteArray>): WatchSubscription {
            val sub = delegate.watch(listener)
            dataWatches.incrementAndGet()
            return WatchSubscription {
                dataCancels.incrementAndGet()
                sub.cancel()
            }
        }

        override fun watchState(listener: Consumer<ConnectionState>): WatchSubscription {
            val sub = delegate.watchState(listener)
            stateWatches.incrementAndGet()
            return WatchSubscription {
                stateCancels.incrementAndGet()
                sub.cancel()
            }
        }
    }
}
