package io.allblue.kotlin

import io.allblue.java.UsbHotplugWatcher
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn

object ALLBlueUsb {
    fun watchHotplug(): Flow<UsbHotplugWatcher.Event> = flow {
        UsbHotplugWatcher.watch().use { watcher ->
            while (true) {
                currentCoroutineContext().ensureActive()
                watcher.next(Duration.ofMillis(50))?.let { emit(it) }
            }
        }
    }.flowOn(Dispatchers.IO)
}
