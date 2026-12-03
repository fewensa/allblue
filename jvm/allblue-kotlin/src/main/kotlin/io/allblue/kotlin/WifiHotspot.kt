package io.allblue.kotlin

import io.allblue.core.ALLBlueException
import kotlinx.coroutines.CancellationException
import io.allblue.core.WifiAccessPoint
import io.allblue.core.WifiHotspotConfig
import io.allblue.core.WifiHotspotInfo
import io.allblue.core.WifiHotspotSession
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
        return withContext(ALLBlue.ioDispatcher) {
            suspendCancellableCoroutine { continuation ->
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
}
