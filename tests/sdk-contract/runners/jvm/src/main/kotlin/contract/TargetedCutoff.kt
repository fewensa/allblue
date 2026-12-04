package contract

import io.allblue.core.ALLBlueException
import io.allblue.kotlin.CoroutinesBleChannel
import io.allblue.kotlin.asCoroutines
import java.util.concurrent.LinkedBlockingQueue
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope

/** Hold the dispatch of a characteristic write until after cancelWrites has returned. */
internal suspend fun checkTargetedCutoff(channel: CoroutinesBleChannel) = coroutineScope {
    val tasks = LinkedBlockingQueue<Runnable>()
    val held = channel.raw.asCoroutines(object : CoroutineDispatcher() {
        override fun dispatch(context: CoroutineContext, block: Runnable) { tasks.add(block) }
    })
    val queued = async(start = CoroutineStart.UNDISPATCHED) {
        runCatching { held.write(byteArrayOf(99), withResponse = true, characteristicUuid = "fff1") }
    }
    val report = async(start = CoroutineStart.UNDISPATCHED) {
        held.writeReport(byteArrayOf(98), withResponse = true, characteristicUuid = "fff1")
    }
    channel.cancelWrites()
    tasks.remove().run()
    tasks.remove().run()
    val cancelled = report.await()
    check(cancelled.outcome() == io.allblue.core.WriteReport.Outcome.CANCELLED)
    check(cancelled.confirmedBytes() == 0L && cancelled.unsubmittedBytes() == 1L)
    val failure = queued.await().exceptionOrNull()
    check(failure is ALLBlueException.Cancelled) { "Expected cancellation before submission, observed $failure" }
}
