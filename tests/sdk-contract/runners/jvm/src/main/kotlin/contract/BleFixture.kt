package contract

import io.allblue.core.*
import io.allblue.core.endpoint.BleEndpoint
import io.allblue.kotlin.*
import io.allblue.java.ALLBlue as JavaBlue
import java.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.flow.take
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

/** Public JVM operations against the deterministic native BLE host in ble_provider.c. */
fun main() = runBlocking {
    val candidates = listOf(
        BleProfileCandidate(BleUuidMatch.exact("FF00"), BleUuidMatch.exact("FF02"), null, BleUuidMatch.exact("FF03")),
        BleProfileCandidate(BleUuidMatch.prefix("0000fff0-"), BleUuidMatch.pattern("*fff1*"), null, null),
    )
    val endpoint = BleEndpoint.builder("fixture").preferredMtu(247).profileCandidates(candidates)
        .ivtFallbackOnCreditTimeout(true).writeStallTimeout(Duration.ofMillis(120))
        .interChunkDelay(Duration.ofMillis(8)).build()
    JavaBlue.open(endpoint).use { ch ->
        check(ch.readCharacteristic("status").contentEquals(ByteArray(512) { 0xa5.toByte() }))
        check(runCatching { ch.readCharacteristic("timeout") }.exceptionOrNull() is ALLBlueException.Timeout)
        check(runCatching { ch.readCharacteristic("ambiguous") }.exceptionOrNull() is ALLBlueException.InvalidArgument)
        check(runCatching { ch.readCharacteristic("status", "wrong", Duration.ofSeconds(2)) }.exceptionOrNull() is ALLBlueException.NotFound)
        check(ch.profileInfo().writeWithResponse() && ch.profileInfo().flowUuid() == null)
        check(ch.mtu().attMtu() == 247 && ch.mtu().maxWritePayload() == null && ch.mtu().peerLimit() == 32)
    }
    val states = withTimeout(3000) { ALLBlueBle.watchAdapterState().take(4).toList() }
    check(ALLBlueBle.adapterState() == BleAdapterState.OFF)
    check(states == listOf(BleAdapterState.OFF, BleAdapterState.ON, BleAdapterState.UNAUTHORIZED, BleAdapterState.UNSUPPORTED))
    val kotlinEndpoint = bleEndpoint("fixture") {
        preferredMtu = 247
        profileCandidates = candidates
        writeStallTimeout = 120.milliseconds
        interChunkDelay = 8.milliseconds
        ivtFallbackOnCreditTimeout = true
    }
    ALLBlue.open(kotlinEndpoint, retry = OpenRetry(2, Duration.ZERO, Duration.ofSeconds(2))).use { ch ->
        check(ch.readCharacteristic("status", "FFF0").size == 512)
        check(ch.profileInfo().writeMode() == WriteMode.CHUNKED)
        val updates = withTimeout(3000) { ch.watchMtu().take(2).toList() }
        check(updates.map { it.attMtu() } == listOf(23, 247))
    }
}
