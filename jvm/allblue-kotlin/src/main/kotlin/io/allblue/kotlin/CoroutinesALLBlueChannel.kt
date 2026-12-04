package io.allblue.kotlin

import io.allblue.core.ALLBlueChannel
import io.allblue.core.ALLBlueException
import io.allblue.core.ALLBluePacket
import io.allblue.core.ConnectionState
import io.allblue.core.DisconnectReason
import io.allblue.core.CustomFlowConfig
import io.allblue.core.WriteReport
import io.allblue.core.WriteMode
import java.nio.ByteBuffer
import java.time.Duration as JavaDuration
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlin.time.toJavaDuration
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.future.await
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.withContext

/**
 * Kotlin Coroutines and Flow facade over [ALLBlueChannel] with 100% symmetric
 * [ByteArray], slice `(ByteArray, Int, Int)`, and [ByteBuffer] suspend overloads.
 */
open class CoroutinesALLBlueChannel(
    val raw: ALLBlueChannel,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    /** Current connection lifecycle state. */
    val state: ConnectionState
        get() = raw.state()

    fun netInfo(): io.allblue.core.NetInfo? = raw.netInfo()

    val disconnectReason: DisconnectReason?
        get() = raw.disconnectReason()

    /** Effective maximum single-write packet size in bytes. */
    val maxPacketSize: Int
        get() = raw.maxPacketSize()

    suspend fun writeReport(data: ByteArray, mode: WriteMode = WriteMode.DEFAULT,
                            onSubmitted: (() -> Unit)? = null): WriteReport =
        raw.writeReportAsync(data, mode, onSubmitted?.let { Runnable(it) }, dispatcher.asExecutor()).await()

    suspend fun writeReport(data: ByteArray, withResponse: Boolean?, characteristicUuid: String? = null,
                            mode: WriteMode = WriteMode.DEFAULT, onSubmitted: (() -> Unit)? = null): WriteReport =
        raw.writeReportAsync(data, mode, withResponse, characteristicUuid, onSubmitted?.let { Runnable(it) },
            dispatcher.asExecutor()).await()

    fun cancelWrites() = raw.cancelWrites()

    /** Writes [data] using [mode]. */
    suspend fun write(data: ByteArray, mode: WriteMode = WriteMode.DEFAULT) {
        write(ByteBuffer.wrap(data), mode)
    }

    suspend fun write(data: ByteArray, withResponse: Boolean?, characteristicUuid: String? = null,
                      mode: WriteMode = WriteMode.DEFAULT) {
        raw.writeAsync(data, mode, withResponse, characteristicUuid, dispatcher.asExecutor()).await()
    }

    /** Writes [length] bytes from [data] starting at [offset] using [mode]. */
    suspend fun write(
        data: ByteArray,
        offset: Int,
        length: Int,
        mode: WriteMode = WriteMode.DEFAULT,
    ) {
        write(ByteBuffer.wrap(data, offset, length), mode)
    }

    /**
     * Writes remaining bytes from [buffer] using [mode], advancing [ByteBuffer.position].
     * Direct buffers automatically take the zero-copy JNI fast path.
     */
    suspend fun write(buffer: ByteBuffer, mode: WriteMode = WriteMode.DEFAULT) {
        raw.writeAsync(buffer, mode, dispatcher.asExecutor()).await()
    }

    /** Reads up to [maxBytes] bytes within [timeout]. */
    suspend fun read(maxBytes: Int = 4096, timeout: Duration = 2.seconds): ByteArray {
        return withContext(dispatcher) { readUntil(deadline(timeout)) { raw.read(maxBytes, it) } }
    }

    /** Reads up to [length] bytes into [buffer] at [offset] within [timeout]. */
    suspend fun read(
        buffer: ByteArray,
        offset: Int = 0,
        length: Int = buffer.size - offset,
        timeout: Duration = 2.seconds,
    ): Int {
        return withContext(dispatcher) { readUntil(deadline(timeout)) { raw.read(buffer, offset, length, it) } }
    }

    /** Reads up to [ByteBuffer.remaining] bytes into [buffer] within [timeout]. */
    suspend fun read(buffer: ByteBuffer, timeout: Duration = 2.seconds): Int {
        return withContext(dispatcher) { readUntil(deadline(timeout)) { raw.read(buffer, it) } }
    }

    /** Reads exactly [length] bytes within [timeout] or throws on timeout/disconnect. */
    suspend fun readExact(length: Int, timeout: Duration = 2.seconds): ByteArray {
        return ByteArray(length).also { readExact(it, timeout = timeout) }
    }

    /** Reads exactly [length] bytes into [buffer] at [offset] within [timeout]. */
    suspend fun readExact(
        buffer: ByteArray,
        offset: Int = 0,
        length: Int = buffer.size - offset,
        timeout: Duration = 2.seconds,
    ) {
        if (offset < 0 || length < 0 || offset > buffer.size - length) throw IndexOutOfBoundsException()
        readExact(ByteBuffer.wrap(buffer, offset, length), timeout)
    }

    /** Reads exactly [ByteBuffer.remaining] bytes into [buffer] within [timeout]. */
    suspend fun readExact(buffer: ByteBuffer, timeout: Duration = 2.seconds) {
        withContext(dispatcher) {
            val end = deadline(timeout)
            val dest = buffer.duplicate()
            do {
                readUntil(end) { raw.read(dest, it) }
            } while (dest.hasRemaining())
            ensureActive()
            buffer.position(dest.position())
        }
    }

    /** Non-blocking read of up to [maxBytes] already-buffered bytes. */
    fun tryRead(maxBytes: Int = 4096): ByteArray = raw.tryRead(maxBytes)

    /** Non-blocking read into [buffer] slice. */
    fun tryRead(
        buffer: ByteArray,
        offset: Int = 0,
        length: Int = buffer.size - offset,
    ): Int = raw.tryRead(buffer, offset, length)

    /** Non-blocking read into [buffer], advancing its position. */
    fun tryRead(buffer: ByteBuffer): Int = raw.tryRead(buffer)

    /** Clears the Track B pull ring buffer without affecting Track A [watch] collectors. */
    fun clearReadBuffer() {
        raw.clearReadBuffer()
    }

    /**
     * Broadcast-Tee inbound data stream (Track A).
     *
     * Cancelling the collecting coroutine immediately unregisters the native watcher via
     * [awaitClose].
     */
    fun watch(): Flow<ByteArray> = callbackFlow {
        val sub = raw.watch({ trySend(it) }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    /** One event per native packet, including the BLE source when available. */
    fun watchPackets(): Flow<ALLBluePacket> = callbackFlow {
        val sub = raw.watchPackets({ trySend(it) }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    /**
     * Connection lifecycle state stream.
     *
     * Cancelling the collecting coroutine immediately unregisters the native state watcher via
     * [awaitClose].
     */
    fun watchState(): Flow<ConnectionState> = callbackFlow {
        val sub = raw.watchState { nextState ->
            trySend(nextState)
        }
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    /** Configures or clears (`null`) a custom flow-control parser for [WriteMode.CUSTOM_FLOW]. */
    fun setCustomFlow(flow: CustomFlowConfig?) {
        raw.setCustomFlow(flow)
    }

    /** Closes the underlying channel and releases native resources idempotently. */
    suspend fun close() {
        withContext(dispatcher) { raw.close() }
    }

    private companion object {
        fun deadline(timeout: Duration): Long {
            val duration = requireTimeout(timeout)
            require(duration <= JavaDuration.ofMillis(0xffff_ffffL)) { "Invalid timeout" }
            return System.nanoTime() + duration.toNanos()
        }

        inline fun <T> CoroutineScope.readUntil(end: Long, read: (JavaDuration) -> T): T {
            while (true) {
                ensureActive()
                val remaining = (end - System.nanoTime()).coerceIn(0, 20_000_000L)
                try {
                    return read(JavaDuration.ofMillis((remaining + 999_999) / 1_000_000))
                } catch (e: ALLBlueException.Timeout) {
                    ensureActive()
                    if (end - System.nanoTime() <= 0) throw e
                }
            }
        }

        fun requireTimeout(timeout: Duration): JavaDuration {
            require(!timeout.isNegative()) { "Timeout must not be negative: $timeout" }
            return timeout.toJavaDuration()
        }
    }
}
