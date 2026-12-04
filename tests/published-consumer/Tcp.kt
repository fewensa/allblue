import io.allblue.core.endpoint.TcpEndpoint
import io.allblue.kotlin.ALLBlue
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.runBlocking

fun main() = runBlocking {
    val endpoint = TcpEndpoint.builder("127.0.0.1", System.getenv("TCP_PORT").toInt()).build()
    JavaTcp.exchange(endpoint)
    val channel = ALLBlue.open(endpoint)
    try {
        channel.write(byteArrayOf(0x41))
        check(channel.readExact(1, 5.seconds).contentEquals(byteArrayOf(0x42)))
    } finally {
        channel.close()
    }
}
