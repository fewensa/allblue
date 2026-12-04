package io.allblue.kotlin

import io.allblue.hid.ALLBlueHidDevice
import io.allblue.hid.ALLBlueHidInfo
import io.allblue.hid.HidInputReport
import io.allblue.hid.HidOpenRetry
import java.util.function.Predicate
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlin.time.toJavaDuration
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.future.await
import kotlinx.coroutines.withContext

/**
 * Watches inbound HID input reports as a cold [Flow] backed by [callbackFlow].
 *
 * Cancelling the collector invokes `HidSubscription.close()`, immediately detaching the native
 * report listener.
 */
fun ALLBlueHidDevice.watchInputReports(): Flow<HidInputReport> = callbackFlow {
    val sub = watchInputReports { report ->
        trySend(report)
    }
    awaitClose { sub.close() }
}.buffer(Channel.UNLIMITED)

/** Suspends while reading a single HID input report on [dispatcher]. */
suspend fun ALLBlueHidDevice.readInputReport(
    capacity: Int = 64,
    timeout: Duration = 2.seconds,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
): HidInputReport {
    require(!timeout.isNegative()) { "Timeout must not be negative: $timeout" }
    val javaTimeout = timeout.toJavaDuration()
    return withContext(dispatcher) { readInputReport(capacity, javaTimeout) }
}

/** Discards buffered input reports on [dispatcher]. */
suspend fun ALLBlueHidDevice.clearReadBufferAsync(dispatcher: CoroutineDispatcher = Dispatchers.IO) {
    withContext(dispatcher) { clearReadBuffer() }
}

/** Suspends while writing a HID output report on [dispatcher]. */
suspend fun ALLBlueHidDevice.writeOutputReportAsync(
    id: Byte,
    payload: ByteArray,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
): Int = writeOutputReportAsync(id, payload, dispatcher.asExecutor()).await()

/** Reports progress for one HID output. Counts cover only [payload]. */
suspend fun ALLBlueHidDevice.writeReportAsync(
    id: Byte,
    payload: ByteArray,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
    onSubmitted: (() -> Unit)? = null,
): io.allblue.hid.HidWriteReport =
    writeReportAsync(id, payload, onSubmitted?.let { Runnable(it) }, dispatcher.asExecutor()).await()

/** Suspends while sending a HID feature report on [dispatcher]. */
suspend fun ALLBlueHidDevice.sendFeatureReportAsync(
    id: Byte,
    payload: ByteArray,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    withContext(dispatcher) { sendFeatureReport(id, payload) }
}

/** Suspends while reading a HID feature report on [dispatcher]. */
suspend fun ALLBlueHidDevice.getFeatureReportAsync(
    id: Byte,
    capacity: Int = 64,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
): ByteArray = withContext(dispatcher) { getFeatureReport(id, capacity) }

/** Coroutines and Flow helpers for standalone [ALLBlueHidDevice] enumeration and discovery. */
object ALLBlueHid {
    suspend fun isDiscovering(dispatcher: CoroutineDispatcher = Dispatchers.IO): Boolean =
        withContext(dispatcher) { ALLBlueHidDevice.isDiscovering() }

    fun watchDiscoveryState(): Flow<Boolean> = callbackFlow {
        val sub = ALLBlueHidDevice.watchDiscoveryState({ trySend(it) }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    /** Returns a snapshot of connected HID devices filtered by [filter]. */
    suspend fun devices(
        filter: ((ALLBlueHidInfo) -> Boolean)? = null,
        dispatcher: CoroutineDispatcher = Dispatchers.IO,
    ): List<ALLBlueHidInfo> {
        val predicate = filter?.let { Predicate<ALLBlueHidInfo>(it) }
        return withContext(dispatcher) { ALLBlueHidDevice.devices(predicate) }
    }

    /** Streams HID hotplug discovery events as a cold [Flow], stopping native discovery on cancel. */
    fun discover(filter: ((ALLBlueHidInfo) -> Boolean)? = null): Flow<ALLBlueHidInfo> = callbackFlow {
        val predicate = filter?.let { Predicate<ALLBlueHidInfo>(it) }
        val sub = ALLBlueHidDevice.discover(predicate) { info ->
            trySend(info)
        }
        // The native callback ABI exposes terminal provider errors on the subscription.
        val status = launch {
            while (true) {
                delay(250)
                sub.checkStatus()
            }
        }
        awaitClose { status.cancel(); sub.close() }
    }.buffer(Channel.UNLIMITED)

    /** Opens a HID device by descriptor [info] on [dispatcher]. */
    suspend fun open(
        info: ALLBlueHidInfo,
        dispatcher: CoroutineDispatcher = Dispatchers.IO,
    ): ALLBlueHidDevice = withContext(dispatcher) { ALLBlueHidDevice.open(info) }

    /** Opens a HID device by platform [idOrPath] on [dispatcher]. */
    suspend fun open(
        idOrPath: String,
        dispatcher: CoroutineDispatcher = Dispatchers.IO,
    ): ALLBlueHidDevice = withContext(dispatcher) { ALLBlueHidDevice.open(idOrPath) }

    suspend fun open(
        info: ALLBlueHidInfo,
        retry: HidOpenRetry,
        dispatcher: CoroutineDispatcher = Dispatchers.IO,
    ): ALLBlueHidDevice = awaitOpen(ALLBlueHidDevice.openAsync(info, retry, dispatcher.asExecutor()))

    suspend fun open(
        idOrPath: String,
        retry: HidOpenRetry,
        dispatcher: CoroutineDispatcher = Dispatchers.IO,
    ): ALLBlueHidDevice = awaitOpen(ALLBlueHidDevice.openAsync(idOrPath, retry, dispatcher.asExecutor()))

    suspend fun openAndroidFd(
        descriptor: Int,
        interfaceNumber: Int,
        retry: HidOpenRetry? = null,
        dispatcher: CoroutineDispatcher = Dispatchers.IO,
    ): ALLBlueHidDevice = awaitOpen(
        ALLBlueHidDevice.openAndroidFdAsync(descriptor, interfaceNumber, retry, dispatcher.asExecutor()),
    )

    private suspend fun awaitOpen(
        future: java.util.concurrent.CompletableFuture<ALLBlueHidDevice>,
    ): ALLBlueHidDevice = kotlinx.coroutines.suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation { future.cancel(false) }
        future.whenComplete { device, error ->
            if (error == null) continuation.resume(device) { _, opened, _ -> opened.close() }
            else continuation.resumeWith(Result.failure(error))
        }
    }

}
