package io.allblue.kotlin

import io.allblue.core.SsidMatch
import io.allblue.core.WifiHotspotConfig
import io.allblue.core.WifiHotspotSession
import io.allblue.core.WifiSecurity
import io.allblue.core.endpoint.TcpEndpoint
import io.allblue.core.endpoint.UdpEndpoint
import java.time.Duration
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test

class SharedHotspotTest {
    @Test fun cancellationDuringReturnClosesTheUndeliveredSession() = runTest {
        val original = ALLBlue.ioDispatcher
        ALLBlue.ioDispatcher = StandardTestDispatcher(testScheduler)
        var closes = 0
        val session = object : WifiHotspotSession {
            override fun info() = error("Unused")
            override fun close() { closes++ }
        }
        try {
            val caller = launch(start = CoroutineStart.UNDISPATCHED) {
                val callerJob = coroutineContext[kotlinx.coroutines.Job]!!
                WifiHotspot.deliverSession {
                    callerJob.cancel()
                    session
                }
            }
            caller.join()
            assertEquals(1, closes)
        } finally {
            ALLBlue.ioDispatcher = original
        }
    }

    @Test fun shareTcpAndUdp() = runBlocking {
        val port = System.getenv("ALLBLUE_HOTSPOT_TCP_PORT")
        assumeTrue(port != null, "requires scripts/test-hotspot-open.py")
        val wifi = WifiHotspotConfig("Printer", SsidMatch.EXACT, null, WifiSecurity.OPEN, true, Duration.ofSeconds(4))
        val tcp = ALLBlue.open(TcpEndpoint.builder("127.0.0.1", port.toInt()).wifi(wifi).build(), interactive = true)
        try {
            val udp = ALLBlue.open(UdpEndpoint.builder("127.0.0.1",
                System.getenv("ALLBLUE_HOTSPOT_UDP_PORT").toInt()).wifi(wifi).build())
            try {
                tcp.write(byteArrayOf(84))
                tcp.close()
                udp.write(byteArrayOf(85))
            } finally { udp.close() }
        } finally { tcp.close() }
    }
}
