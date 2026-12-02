package io.allblue.kotlin

import io.allblue.core.WifiAccessPoint
import io.allblue.core.WifiHotspotConfig
import io.allblue.core.WifiHotspotInfo
import io.allblue.core.WifiHotspotSession
import java.time.Duration
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext

object WifiHotspot {
    suspend fun scanAccessPoints(timeout: Duration): List<WifiAccessPoint> =
        withContext(ALLBlue.ioDispatcher) { io.allblue.java.WifiHotspot.scanAccessPoints(timeout) }

    suspend fun currentNetwork(): WifiHotspotInfo? =
        withContext(ALLBlue.ioDispatcher) { io.allblue.java.WifiHotspot.currentNetwork().orElse(null) }

    suspend fun connect(config: WifiHotspotConfig): WifiHotspotSession {
        var session: WifiHotspotSession? = null
        return try {
            withContext(ALLBlue.ioDispatcher) { io.allblue.java.WifiHotspot.connect(config).also { session = it } }
        } catch (cancelled: CancellationException) {
            withContext(NonCancellable + ALLBlue.ioDispatcher) { session?.close() }
            throw cancelled
        }
    }
}
