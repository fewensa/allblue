package io.allblue.kotlin

import io.allblue.core.AccessRequest
import io.allblue.core.AccessResult
import io.allblue.core.ALLBlueChannel
import io.allblue.core.ALLBlueDevice
import io.allblue.core.Transport
import io.allblue.core.WatchSubscription
import io.allblue.core.endpoint.Endpoint
import java.util.function.Consumer
import java.util.function.Predicate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.withContext

/**
 * Global 3-method Kotlin Coroutines and Flow entrypoint for ALLBlue transports.
 */
object ALLBlue {
    fun supportedTransports(): Set<Transport> = io.allblue.java.ALLBlue.supportedTransports()

    fun supportsTransport(transport: Transport): Boolean =
        io.allblue.java.ALLBlue.supportsTransport(transport)


    internal interface Backend {
        fun open(endpoint: Endpoint): ALLBlueChannel
        fun devices(transport: Transport, filter: Predicate<ALLBlueDevice>?): List<ALLBlueDevice>
        fun discover(
            transport: Transport,
            filter: Predicate<ALLBlueDevice>?,
            listener: Consumer<ALLBlueDevice>,
        ): WatchSubscription
    }

    private object JavaBackend : Backend {
        override fun open(endpoint: Endpoint): ALLBlueChannel = io.allblue.java.ALLBlue.open(endpoint)

        override fun devices(
            transport: Transport,
            filter: Predicate<ALLBlueDevice>?,
        ): List<ALLBlueDevice> = io.allblue.java.ALLBlue.devices(transport, filter)

        override fun discover(
            transport: Transport,
            filter: Predicate<ALLBlueDevice>?,
            listener: Consumer<ALLBlueDevice>,
        ): WatchSubscription = io.allblue.java.ALLBlue.discover(transport, filter, listener)
    }

    @Volatile
    internal var backend: Backend = JavaBackend

    @Volatile
    internal var ioDispatcher: CoroutineDispatcher = Dispatchers.IO

    internal fun resetForTesting() {
        backend = JavaBackend
        ioDispatcher = Dispatchers.IO
    }

    suspend fun accessStatus(request: AccessRequest): AccessResult =
        awaitAccess(io.allblue.java.ALLBlue.accessStatusAsync(request))

    suspend fun requestAccess(request: AccessRequest): AccessResult =
        awaitAccess(io.allblue.java.ALLBlue.requestAccessAsync(request))

    private suspend fun awaitAccess(future: java.util.concurrent.CompletableFuture<AccessResult>): AccessResult =
        kotlinx.coroutines.suspendCancellableCoroutine { continuation ->
            continuation.invokeOnCancellation { future.cancel(false) }
            future.whenComplete { result, error ->
                continuation.resumeWith(if (error == null) Result.success(result) else Result.failure(error))
            }
        }

    /**
     * Opens a connected byte-stream channel on [ioDispatcher].
     *
     * If the calling coroutine is cancelled while the native open completes, the opened channel
     * is closed immediately so native resources never leak.
     */
    suspend fun open(endpoint: io.allblue.core.endpoint.BleEndpoint): CoroutinesBleChannel =
        open(endpoint as Endpoint) as CoroutinesBleChannel

    suspend fun open(endpoint: Endpoint): CoroutinesALLBlueChannel {
        val dispatcher = ioDispatcher
        var opened: ALLBlueChannel? = null
        return try {
            withContext(dispatcher) {
                val ch = backend.open(endpoint)
                opened = ch
                ch.asCoroutines(dispatcher)
            }
        } catch (cancelled: CancellationException) {
            opened?.let { ch ->
                withContext(NonCancellable) {
                    runCatching { ch.close() }
                }
            }
            throw cancelled
        }
    }

    suspend fun open(endpoint: io.allblue.core.endpoint.BleEndpoint, interactive: Boolean = false,
                     retry: io.allblue.core.OpenRetry? = null): CoroutinesBleChannel =
        open(endpoint as Endpoint, interactive, retry) as CoroutinesBleChannel

    suspend fun open(endpoint: Endpoint, interactive: Boolean = false,
                     retry: io.allblue.core.OpenRetry? = null): CoroutinesALLBlueChannel =
        kotlinx.coroutines.suspendCancellableCoroutine { continuation ->
            val future = io.allblue.java.ALLBlue.openAsync(endpoint, interactive, retry)
            continuation.invokeOnCancellation { future.cancel(false) }
            future.whenComplete { channel, error ->
                if (error != null) continuation.resumeWith(Result.failure(error))
                else continuation.resume(channel.asCoroutines(ioDispatcher)) { _, _, _ -> channel.close() }
            }
        }

    /**
     * Returns an immediate snapshot of available devices for [transport], filtered by [filter].
     */
    suspend fun devices(
        transport: Transport = Transport.ALL,
        filter: ((ALLBlueDevice) -> Boolean)? = null,
    ): List<ALLBlueDevice> {
        val predicate = filter?.let { Predicate<ALLBlueDevice>(it) }
        return withContext(ioDispatcher) {
            backend.devices(transport, predicate)
        }
    }

    suspend fun isDiscovering(transport: Transport = Transport.ALL): Boolean =
        withContext(ioDispatcher) { io.allblue.java.ALLBlue.isDiscovering(transport) }

    fun watchDiscoveryState(transport: Transport = Transport.ALL): Flow<Boolean> = callbackFlow {
        val sub = io.allblue.java.ALLBlue.watchDiscoveryState(transport, { trySend(it) }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    fun discover(options: io.allblue.core.ClassicDiscoveryOptions): Flow<ALLBlueDevice> = callbackFlow {
        val sub = io.allblue.java.ALLBlue.discover(options, { trySend(it) }, { close() }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    fun discover(options: io.allblue.core.NetDiscoveryOptions): Flow<ALLBlueDevice> = discover(options, null)

    fun discover(options: io.allblue.core.NetDiscoveryOptions, filter: ((ALLBlueDevice) -> Boolean)?)
            : Flow<ALLBlueDevice> = discover(options, false, filter)

    fun discover(options: io.allblue.core.NetDiscoveryOptions, interactive: Boolean, filter: ((ALLBlueDevice) -> Boolean)? = null)
            : Flow<ALLBlueDevice> = callbackFlow {
        val predicate = filter?.let { test -> java.util.function.Predicate<ALLBlueDevice> { test(it) } }
        val sub = io.allblue.java.ALLBlue.discover(options, interactive, predicate, { trySend(it) }, { close() }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    fun discover(
        transport: Transport,
        interactive: Boolean,
        filter: ((ALLBlueDevice) -> Boolean)? = null,
    ): Flow<ALLBlueDevice> = callbackFlow {
        val predicate = filter?.let { Predicate<ALLBlueDevice>(it) }
        val sub = io.allblue.java.ALLBlue.discover(
            transport, interactive, predicate, { trySend(it) }, { close() }, { close(it) },
        )
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)

    /**
     * Starts live device discovery for [transport] as a cold [Flow].
     *
     * Cancelling the collecting coroutine invokes [WatchSubscription.close] via [awaitClose],
     * immediately stopping the underlying native scan.
     */
    fun discover(
        transport: Transport = Transport.ALL,
        filter: ((ALLBlueDevice) -> Boolean)? = null,
    ): Flow<ALLBlueDevice> = callbackFlow {
        val predicate = filter?.let { Predicate<ALLBlueDevice>(it) }
        val sub = backend.discover(transport, predicate) { device ->
            trySend(device)
        }
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)
}

/**
 * Wraps an [ALLBlueChannel] as a [CoroutinesALLBlueChannel] using [dispatcher] for blocking I/O.
 */
fun ALLBlueChannel.asCoroutines(
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
): CoroutinesALLBlueChannel =
    if (this is io.allblue.core.BleChannel) CoroutinesBleChannel(this, dispatcher) else CoroutinesALLBlueChannel(this, dispatcher)

/**
 * Executes [block] and guarantees [CoroutinesALLBlueChannel.close] runs even under cancellation.
 */
suspend inline fun <R> CoroutinesALLBlueChannel.use(
    block: (CoroutinesALLBlueChannel) -> R,
): R {
    var primaryFailure: Throwable? = null
    return try {
        block(this)
    } catch (t: Throwable) {
        primaryFailure = t
        throw t
    } finally {
        withContext(NonCancellable) {
            if (primaryFailure == null) {
                close()
            } else {
                try {
                    close()
                } catch (closeFailure: Throwable) {
                    primaryFailure.addSuppressed(closeFailure)
                }
            }
        }
    }
}
