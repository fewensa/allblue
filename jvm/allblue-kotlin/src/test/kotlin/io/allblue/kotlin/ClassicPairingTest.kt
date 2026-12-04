package io.allblue.kotlin

import io.allblue.core.AccessRequest
import io.allblue.core.AccessStatus
import io.allblue.core.PairingChallenge
import io.allblue.core.PairingReply
import io.allblue.core.endpoint.ClassicEndpoint
import java.util.concurrent.CompletableFuture
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertSame
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test

class ClassicPairingTest {
    @Test
    fun scopedHandlerAndCoroutineCancellation() = runBlocking {
        assumeTrue(System.getenv("ALLBLUE_PAIRING_FIXTURE") == "1")
        val target = ClassicEndpoint.builder("00:11:22:33:44:55").rfcommChannel(3).build()
        withTimeout(3_000) {
            val reply = CompletableFuture<PairingReply>()
            val delivered = CompletableDeferred<PairingChallenge>()
            val request = AccessRequest.pair(target) { prompt ->
                delivered.complete(prompt)
                reply
            }
            assertEquals(AccessStatus.PAIRING_NEEDED, ALLBlue.accessStatus(request).status())
            val cancelled = async { ALLBlue.requestAccess(request) }
            assertEquals(target.deviceId(), delivered.await().deviceId())
            cancelled.cancelAndJoin()
            reply.complete(PairingReply.accept())
            val ready = ALLBlue.requestAccess(AccessRequest.pair(target) {
                CompletableFuture.completedFuture(PairingReply.accept())
            })
            assertEquals(AccessStatus.READY, ready.status())
            assertSame(target, ready.endpoint())
        }
    }
}
