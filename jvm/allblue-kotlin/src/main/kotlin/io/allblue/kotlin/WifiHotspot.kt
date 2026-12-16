package io.allblue.kotlin

import io.allblue.core.ALLBlueException
import kotlinx.coroutines.CancellationException
import io.allblue.core.WifiAccessPoint
import io.allblue.core.WifiHotspotConfig
import io.allblue.core.WifiHotspotInfo
import io.allblue.core.WifiHotspotSession
import io.allblue.core.WifiHotspotState
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.takeWhile
import java.time.Duration
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.withContext

object WifiHotspot {
    suspend fun scanAccessPoints(timeout: Duration): List<WifiAccessPoint> =
        withContext(ALLBlue.ioDispatcher) { io.allblue.java.WifiHotspot.scanAccessPoints(timeout) }

    suspend fun currentNetwork(): WifiHotspotInfo? =
        withContext(ALLBlue.ioDispatcher) { io.allblue.java.WifiHotspot.currentNetwork().orElse(null) }

    suspend fun connect(config: WifiHotspotConfig): WifiHotspotSession {
        return deliverSession {
            suspendCancellableCoroutine<WifiHotspotSession> { continuation ->
                val token = io.allblue.java.WifiHotspot.Cancellation()
                // Serialize a late cancellation with freeing the token.
                var finished = false
                continuation.invokeOnCancellation {
                    synchronized(token) { if (!finished) token.cancelConnect() }
                }
                try {
                    val session = io.allblue.java.WifiHotspot.connect(config, token)
                    continuation.resume(session) { _, value, _ -> value.close() }
                } catch (error: ALLBlueException.Cancelled) {
                    continuation.cancel(CancellationException(error.message, error))
                } catch (error: Exception) {
                    continuation.resumeWithException(error)
                } finally {
                    synchronized(token) { finished = true; token.close() }
                }
            }
        }
    }

    internal suspend fun deliverSession(join: suspend () -> WifiHotspotSession): WifiHotspotSession {
        var acquired: WifiHotspotSession? = null
        return try {
            withContext(ALLBlue.ioDispatcher) { join().also { acquired = it } }
        } catch (cancelled: CancellationException) {
            // Cancellation can discard a successful result on the dispatch back to the caller.
            acquired?.let { session -> runCatching { session.close() } }
            throw cancelled
        }
    }
}


/** Observe an explicit hotspot session. Cancelling this flow leaves the session open. */
fun WifiHotspotSession.watchState(): Flow<WifiHotspotState> = callbackFlow<WifiHotspotState> {
    val watch = watchState({ trySend(it) }, { close() }, { close(it) })
    awaitClose { watch.cancel() }
}.buffer(Channel.UNLIMITED).takeWhile { !isClosed() }
