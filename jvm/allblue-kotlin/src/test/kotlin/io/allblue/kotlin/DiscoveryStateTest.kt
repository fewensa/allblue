package io.allblue.kotlin

import io.allblue.core.Transport
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Test

class DiscoveryStateTest {
    @Test fun idleFlowCancelsAfterDeliveringItsSnapshot() = runBlocking {
        assertFalse(ALLBlue.isDiscovering(Transport.NET))
        assertFalse(withTimeout(3000) { ALLBlue.watchDiscoveryState(Transport.NET).first() })
    }
}
