package io.allblue.kotlin

import io.allblue.core.Transport
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.Assertions.assertFalse

class InteractiveDiscoveryTest {
    @Test fun cancelClosesInteractiveNativeScan() = runBlocking {
        assumeTrue(System.getProperty("os.name") == "Linux")
        val scan = launch { ALLBlue.discover(Transport.SERIAL, interactive = true).collect {} }
        try {
            withTimeout(3_000) {
                while (!ALLBlue.isDiscovering(Transport.SERIAL)) delay(10)
            }
        } finally {
            scan.cancelAndJoin()
        }
        assertFalse(ALLBlue.isDiscovering(Transport.SERIAL))
    }
}
