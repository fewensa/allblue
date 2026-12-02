package contract

import io.allblue.core.*
import io.allblue.hid.*
import io.allblue.kotlin.*
import java.util.concurrent.Executors
import java.util.function.Consumer
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.Flow

class KotlinOps : Ops() {
    private lateinit var channel: CoroutinesALLBlueChannel
    override fun attach(ch: ALLBlueChannel) { channel = CoroutinesALLBlueChannel(ch) }
    override fun write(b: ByteArray) = runBlocking { channel.write(b) }
    override fun read(n: Int, ms: Int, exact: Boolean) = runBlocking {
        if (exact) channel.readExact(n, ms.milliseconds) else channel.read(n, ms.milliseconds)
    }
    override fun clear() = channel.clearReadBuffer()
    override fun poll(n: Int) = channel.tryRead(n)
    override fun flow(config: CustomFlowConfig?) = channel.setCustomFlow(config)
    override fun close() = runBlocking { channel.close() }
    override fun cancel(ms: Int) = runBlocking {
        val read = async { channel.readExact(1, 2.seconds) }
        delay(ms.toLong())
        check(read.isActive)
        val start = System.nanoTime()
        read.cancelAndJoin()
        check(read.isCancelled && System.nanoTime() - start < 250_000_000)
    }

    private fun <T> collect(flow: Flow<T>, sink: Consumer<T>): AutoCloseable {
        val executor = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
        val scope = CoroutineScope(executor)
        val collector = scope.launch { flow.collect { sink.accept(it) } }
        // callbackFlow launches its producer on this dispatcher. Drain both the
        // collector and the producer's first turn before injecting peer events.
        runBlocking { withContext(executor) { yield() } }
        return AutoCloseable { runBlocking { collector.cancelAndJoin() }; scope.cancel(); executor.close() }
    }
    override fun watch(sink: Consumer<ByteArray>) = collect(channel.watch(), sink)
    override fun states(sink: Consumer<ConnectionState>) = collect(channel.watchState(), sink)
    override fun reports(sink: Consumer<HidInputReport>) = collect(hid.watchInputReports(), sink)
    override fun input(cap: Int, ms: Int) = runBlocking { hid.readInputReport(cap, ms.milliseconds) }
    override fun output(id: Byte, b: ByteArray) { runBlocking { check(hid.writeOutputReportAsync(id, b) == b.size) } }
    override fun send(id: Byte, b: ByteArray) = runBlocking { hid.sendFeatureReportAsync(id, b) }
    override fun feature(id: Byte) = runBlocking { hid.getFeatureReportAsync(id, 4096) }
    override fun clearHid() = runBlocking { hid.clearReadBufferAsync() }
}
