package io.allblue.kotlin

import io.allblue.core.NetDetail
import io.allblue.core.NetDiscoveryOptions
import io.allblue.core.UdpProbeSpec
import io.allblue.core.UdpProbeTarget
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.SocketTimeoutException
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Test

class NetDiscoveryTest {
    @Test fun flowFinishesAfterAcceptingAReply() {
        runBlocking {
            val host = InetAddress.getByName("127.0.0.1")
            val binding = ALLBlueNet.interfaces().single { it.binding().localIp() == host.hostAddress }.binding()
            DatagramSocket(0, host).use { peer ->
                DatagramSocket(0, host).use { late ->
                    peer.soTimeout = 3000
                    val reply = byteArrayOf(21)
                    val responder = async(Dispatchers.IO) {
                        val query = DatagramPacket(ByteArray(8), 8)
                        peer.receive(query)
                        peer.send(DatagramPacket(reply, reply.size, query.socketAddress))
                    }
                    fun probe(socket: DatagramSocket, delay: Long) =
                        UdpProbeSpec(socket.localPort, byteArrayOf(42), UdpProbeTarget.HOST_SWEEP,
                            "127.0.0.1/32", Duration.ofMillis(100), 0, Duration.ofMillis(delay), 1)
                    val options = NetDiscoveryOptions(binding, listOf(probe(peer, 0), probe(late, 800)),
                        emptyList(), emptyList(), null, true, true)
                    val devices = withTimeout(3000) {
                        ALLBlue.discover(options, interactive = true) {
                            (it.detail() as NetDetail).rawProbeResponse().contentEquals(reply)
                        }.toList()
                    }
                    responder.await()
                    assertEquals(peer.localPort, (devices.single().detail() as NetDetail).port())
                    late.soTimeout = 900
                    assertThrows(SocketTimeoutException::class.java) { late.receive(DatagramPacket(ByteArray(8), 8)) }
                }
            }
        }
    }
}
