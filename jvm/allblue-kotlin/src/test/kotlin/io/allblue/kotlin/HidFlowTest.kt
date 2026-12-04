package io.allblue.kotlin

import io.allblue.hid.TestHidLoopback
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.Timeout

@Timeout(15)
class HidFlowTest {

    @Test fun queuedOutputReportHonorsCancellationCutoff() = kotlinx.coroutines.runBlocking {
        val tasks = java.util.concurrent.LinkedBlockingQueue<Runnable>()
        val held = object : kotlinx.coroutines.CoroutineDispatcher() {
            override fun dispatch(context: kotlin.coroutines.CoroutineContext, block: Runnable) { tasks.add(block) }
        }
        TestHidLoopback.open().use { hid ->
            val queued = async(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) {
                hid.writeReportAsync(4, byteArrayOf(1, 2), held)
            }
            hid.cancelWrites()
            tasks.remove().run()
            assertEquals(io.allblue.hid.HidWriteReport.Outcome.CANCELLED, queued.await().outcome())
            assertEquals(1, hid.writeOutputReportAsync(4, byteArrayOf(42)))
        }
    }

    @Test
    fun activityFlowReturnsCurrentStateAndReleasesACancelledCollector() = kotlinx.coroutines.runBlocking {
        assertEquals(false, ALLBlueHid.watchDiscoveryState().first())
        io.allblue.hid.ALLBlueHidDevice.discover { }.use {
            assertEquals(true, ALLBlueHid.watchDiscoveryState().first())
            assertTrue(ALLBlueHid.isDiscovering())
        }
        assertEquals(false, ALLBlueHid.isDiscovering())
    }

    @Test
    fun hidWatchInputReportsFlowDeliversReportsAndCancelsCleanly() = runTest {
        TestHidLoopback.open().use { hid ->
            val started = CountDownLatch(1)
            val watchedDeferred = async(Dispatchers.Default) {
                hid.watchInputReports()
                    .onStart { started.countDown() }
                    .take(3)
                    .toList()
            }
            assertTrue(started.await(2, TimeUnit.SECONDS))
            // Allow callbackFlow producer block to register native watch subscription.
            Thread.sleep(30)

            val reportIds = byteArrayOf(0x00, 0x02, 0xFF.toByte())
            for (id in reportIds) {
                val payload = byteArrayOf(0x00, id, 0x42)
                assertEquals(3, hid.writeOutputReportAsync(id, payload))
                val readReport = hid.readInputReport(capacity = 3, timeout = 2.seconds)
                assertEquals(id.toInt() and 0xFF, readReport.reportId())
                assertArrayEquals(payload, readReport.data())

                hid.sendFeatureReportAsync(id, payload)
                assertArrayEquals(payload, hid.getFeatureReportAsync(id, capacity = 3))
            }

            val watched = withContext(Dispatchers.Default) {
                withTimeout(2.seconds) { watchedDeferred.await() }
            }
            assertEquals(3, watched.size)
            for (index in reportIds.indices) {
                val id = reportIds[index]
                assertEquals(id.toInt() and 0xFF, watched[index].reportId())
                assertArrayEquals(byteArrayOf(0x00, id, 0x42), watched[index].data())
            }

            // Cancelling a cold HID report watcher unsubscribes cleanly without hanging close().
            val bgStarted = CountDownLatch(1)
            val bgWatch = launch(Dispatchers.Default) {
                hid.watchInputReports()
                    .onStart { bgStarted.countDown() }
                    .collect { }
            }
            assertTrue(bgStarted.await(2, TimeUnit.SECONDS))
            Thread.sleep(30)
            bgWatch.cancelAndJoin()
        }
    }

    @Test
    fun hidDevicesAndDiscoverRespectCancellation() = runTest {
        assertTrue(ALLBlueHid.devices(filter = { false }).isEmpty())
        val started = CountDownLatch(1)
        val job = launch(Dispatchers.Default) {
            ALLBlueHid.discover(filter = { false })
                .onStart { started.countDown() }
                .collect { }
        }
        assertTrue(started.await(2, TimeUnit.SECONDS))
        Thread.sleep(30)
        job.cancelAndJoin()
    }
}
