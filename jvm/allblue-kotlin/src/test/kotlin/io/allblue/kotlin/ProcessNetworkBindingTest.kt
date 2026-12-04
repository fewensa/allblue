package io.allblue.kotlin

import io.allblue.core.ALLBlueException
import io.allblue.core.NetworkBinding
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Test

class ProcessNetworkBindingTest {
    @Test fun desktopHostReportsUnsupported() {
        assertThrows(ALLBlueException.Unsupported::class.java) {
            runBlocking {
                ProcessNetworkBinding.acquire(NetworkBinding(null, 0, null, 42))
            }
        }
    }
}
