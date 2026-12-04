package io.allblue.kotlin

import io.allblue.core.OpenRetry
import io.allblue.core.endpoint.TcpEndpoint
import java.net.ServerSocket
import java.time.Duration
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class OpenRetryTest {
    @Test fun optionsReachNativeOpen() = runBlocking {
        ServerSocket(0).use { server ->
            val target = TcpEndpoint.builder("127.0.0.1", server.localPort).build()
            ALLBlue.open(target, retry = OpenRetry(2, Duration.ZERO, Duration.ofSeconds(2))).use { channel ->
                server.accept().use { peer ->
                    channel.write(byteArrayOf(21))
                    assertEquals(21, peer.getInputStream().read())
                }
            }
        }
    }
}
