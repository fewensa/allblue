package io.allblue.kotlin

import io.allblue.core.NetworkBinding
import io.allblue.core.WifiHotspotConfig
import io.allblue.java.ProcessNetworkBinding as Lease
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlin.coroutines.resumeWithException

object ProcessNetworkBinding {
    suspend fun acquire(binding: NetworkBinding): Lease = acquireLease { Lease.acquire(binding) }

    suspend fun acquire(wifi: WifiHotspotConfig, interactive: Boolean = false): Lease =
        acquireLease { Lease.acquire(wifi, interactive) }

    private suspend fun acquireLease(open: () -> Lease): Lease = withContext(ALLBlue.ioDispatcher) {
        suspendCancellableCoroutine { continuation ->
            try {
                continuation.resume(open()) { _, lease, _ -> lease.close() }
            } catch (error: Exception) {
                continuation.resumeWithException(error)
            }
        }
    }
}
