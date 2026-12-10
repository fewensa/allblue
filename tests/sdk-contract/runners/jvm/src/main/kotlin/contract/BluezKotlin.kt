package contract

import io.allblue.core.ALLBlueException
import io.allblue.core.Transport
import io.allblue.kotlin.ALLBlue
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.runBlocking

/** Kotlin coroutine consumer; the peer independently observes packet bytes and pacing. */
fun main() = runBlocking {
    val devices = ALLBlue.devices(Transport.BLE)
    BluezConsumer.verifyAdvertisement(devices)
    ALLBlue.open(BluezConsumer.paced(BluezConsumer.id(devices, "FF"))).use { ch ->
        check(ch.profileInfo().writeWithResponse())
        val value = ch.readCharacteristic("fff3", "fff0", 2.seconds)
        check(value.size == 512 && value.last() == 255.toByte())
        checkTargetedCutoff(ch)
        val completed = ch.writeReport(BluezConsumer.ramp(0, 42), withResponse = true, characteristicUuid = "fff1")
        check(completed.outcome() == io.allblue.core.WriteReport.Outcome.SUCCESS && completed.confirmedBytes() == 42L)
    }
    val id = BluezConsumer.id(devices, "01")
    ALLBlue.open(BluezConsumer.printer(id, false)).use { ch ->
        val job = BluezConsumer.ramp(0, 25)
        check(runCatching { ch.write(job) }.exceptionOrNull() is ALLBlueException.Timeout)
        ch.readCharacteristic("ff05")
        BluezConsumer.partial(ch.writeReport(job))
        ch.readCharacteristic("ff04")
        ch.write(job, offset = 11, length = 14)
        check(ch.mtu().peerLimit() == 11)
    }
    ALLBlue.open(BluezConsumer.printer(id, true)).use { ch ->
        ch.readCharacteristic("ff05")
        ch.write(BluezConsumer.ramp(128, 25))
    }
}
