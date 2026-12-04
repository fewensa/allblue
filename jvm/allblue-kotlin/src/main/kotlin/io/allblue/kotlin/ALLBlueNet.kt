package io.allblue.kotlin

import io.allblue.core.NetInterface
import kotlinx.coroutines.withContext

object ALLBlueNet {
    suspend fun interfaces(): List<NetInterface> =
        withContext(ALLBlue.ioDispatcher) { io.allblue.java.ALLBlueNet.interfaces() }
}
