package io.allblue.kotlin

import io.allblue.core.ALLBlueDevice
import io.allblue.java.ALLBlueClassic as JavaClassic
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.withContext

object ALLBlueClassic {
    data class AccessoryEvent(val attached: Boolean, val device: ALLBlueDevice)

    suspend fun showAccessoryPicker(timeout: Duration = Duration.ofSeconds(60)) =
        withContext(Dispatchers.IO) { JavaClassic.showAccessoryPicker(timeout) }

    fun watchAccessories(): Flow<AccessoryEvent> = flow {
        JavaClassic.watchAccessories().use { watcher ->
            while (true) {
                currentCoroutineContext().ensureActive()
                val event = watcher.next(false)
                if (event == null) delay(20) else emit(AccessoryEvent(event.attached, event.device))
            }
        }
    }.flowOn(Dispatchers.IO)
}
