package io.allblue.kotlin

import io.allblue.core.CustomDriver
import io.allblue.core.endpoint.CustomEndpoint
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test

class CustomEndpointTest {
    @Test fun borrowedExternalConnection() = runBlocking {
        var attached: CustomDriver.Sink? = null
        val driver = object : CustomDriver {
            override fun attach(sink: CustomDriver.Sink) { attached = sink }
            override fun detach(sink: CustomDriver.Sink) { assertSame(attached, sink); attached = null }
            override fun maxPacketSize() = 4
            override fun writePacket(packet: ByteArray, write: CustomDriver.Write): Int {
                attached!!.receive(packet)
                return packet.size
            }
            override fun close() { error("Borrowed driver closed") }
        }
        ALLBlue.open(CustomEndpoint(driver)).use { ch ->
            val command = byteArrayOf(1, 2, 3, 4, 5)
            ch.write(command)
            assertArrayEquals(command, ch.readExact(command.size, 2.seconds))
        }
        assertNull(attached)
    }
}
