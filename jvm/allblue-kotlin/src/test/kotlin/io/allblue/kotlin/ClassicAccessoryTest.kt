package io.allblue.kotlin

import io.allblue.core.ALLBlueException
import java.time.Duration
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.flow.first
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test

class ClassicAccessoryTest {
    @Test
    fun fixturePickerAndFlowCleanup() = runBlocking {
        assumeTrue(System.getenv("ALLBLUE_MFI_FIXTURE") != null)

        var cancelled = false
        try {
            ALLBlueClassic.showAccessoryPicker(Duration.ofSeconds(1))
        } catch (_: ALLBlueException.Cancelled) {
            cancelled = true
        }
        assertTrue(cancelled)

        val attached = withTimeout(2_000) {
            ALLBlueClassic.watchAccessories().first()
        }
        assertTrue(attached.attached)

        // first() cancels the flow and closes its Java watcher. A new watcher
        // must be able to register and receive the initial attachment.
        val second = withTimeout(2_000) {
            ALLBlueClassic.watchAccessories().first()
        }
        assertTrue(second.attached)
    }
}
