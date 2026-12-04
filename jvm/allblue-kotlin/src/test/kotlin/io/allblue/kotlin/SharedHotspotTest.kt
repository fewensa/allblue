package io.allblue.kotlin

import io.allblue.core.SsidMatch
import io.allblue.core.WifiHotspotConfig
import io.allblue.core.WifiSecurity
import io.allblue.core.endpoint.TcpEndpoint
import io.allblue.core.endpoint.UdpEndpoint
import java.time.Duration
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test

class SharedHotspotTest {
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
