package io.allblue.kotlin

import io.allblue.core.BleAdapterState
import io.allblue.core.BleChannel
import io.allblue.core.BleMtu
import io.allblue.core.BleProfileInfo
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlin.time.toJavaDuration
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.withContext

object ALLBlueBle {
    suspend fun adapterState(): BleAdapterState = withContext(Dispatchers.IO) { io.allblue.java.ALLBlueBle.adapterState() }

    fun watchAdapterState(): Flow<BleAdapterState> = callbackFlow {
        val sub = io.allblue.java.ALLBlueBle.watchAdapterState({ trySend(it) }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)
}

class CoroutinesBleChannel internal constructor(private val ble: BleChannel, private val io: CoroutineDispatcher) :
    CoroutinesALLBlueChannel(ble, io) {
    suspend fun readCharacteristic(characteristicUuid: String, serviceUuid: String? = null,
                                   timeout: Duration = 2.seconds): ByteArray = withContext(io) {
        ble.readCharacteristic(characteristicUuid, serviceUuid, timeout.toJavaDuration())
    }
    suspend fun mtu(): BleMtu = withContext(io) { ble.mtu() }
    suspend fun profileInfo(): BleProfileInfo = withContext(io) { ble.profileInfo() }
    fun watchMtu(): Flow<BleMtu> = callbackFlow {
        val sub = ble.watchMtu({ trySend(it) }, { close(it) })
        awaitClose { sub.close() }
    }.buffer(Channel.UNLIMITED)
}

suspend inline fun <R> CoroutinesBleChannel.use(block: (CoroutinesBleChannel) -> R): R =
    (this as CoroutinesALLBlueChannel).use { block(this) }
