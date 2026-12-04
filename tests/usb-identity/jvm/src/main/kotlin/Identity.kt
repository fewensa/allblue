import io.allblue.core.ALLBlueException
import io.allblue.core.Transport
import io.allblue.kotlin.ALLBlue
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking

fun main() = runBlocking {
    val events = io.allblue.kotlin.ALLBlueUsb.watchHotplug().take(3).toList()
    check(events.map { it.kind } == io.allblue.java.UsbHotplugWatcher.Kind.values().toList())
    check(events.all { it.device.id() == "attachment-a" })
    val devices = ALLBlue.devices(Transport.USB)
    for (tag in listOf("A", "B")) {
        val ep = devices.single { it.id().contains("&" + tag.repeat(3) + "&") }.toEndpoint()
        val channel = ALLBlue.open(ep)
        try {
            channel.write(byteArrayOf(0x53))
            check(channel.readExact(1).single() == tag.single().code.toByte())
        } finally { channel.close() }
        if (tag == "A") {
            try { ALLBlue.open(ep).close(); error("Stale selector opened") }
            catch (expected: ALLBlueException.NotFound) {}
        }
    }
}
