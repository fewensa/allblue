import io.allblue.core.AccessRequest
import io.allblue.core.AccessStatus
import io.allblue.core.Transport
import io.allblue.core.endpoint.UsbEndpoint
import io.allblue.kotlin.ALLBlue
import java.io.File
import kotlinx.coroutines.runBlocking

fun main(args: Array<String>) = runBlocking {
    if (args.contentEquals(arrayOf("--native-fd"))) {
        val fd = System.getenv("USB_NATIVE_FD").toInt()
        val endpoint = UsbEndpoint.builder(0x1209, 1).deviceId("borrowed-fd").androidFd(fd).build()
        val result = ALLBlue.requestAccess(AccessRequest.open(endpoint))
        check(result.status() == AccessStatus.READY)
        check((result.endpoint() as UsbEndpoint).androidFd() == fd)
        check(File("/proc/self/fd/$fd").exists())
        return@runBlocking
    }

    val discovery = AccessRequest.discover(Transport.USB)
    check(ALLBlue.accessStatus(discovery).status() == AccessStatus.READY)
    check(ALLBlue.requestAccess(discovery).endpoint() == null)
    val devices = ALLBlue.devices(Transport.USB)
    check(devices.size == 2)
    for (tag in "AB") {
        val id = "attachment-${tag.lowercaseChar()}"
        val target = devices.single { it.id() == id }.toEndpoint() as UsbEndpoint
        val request = AccessRequest.open(target)
        check(ALLBlue.accessStatus(request).status() == AccessStatus.PERMISSION_NEEDED)
        val result = ALLBlue.requestAccess(request)
        val failure = when (System.getenv("USB_FIXTURE_REPLY")) {
            "denied" -> AccessStatus.DENIED
            "timeout" -> AccessStatus.TIMEOUT
            else -> null
        }
        if (failure != null) {
            check(result.status() == failure)
            check(result.endpoint() == null)
            check(ALLBlue.accessStatus(request).status() == AccessStatus.PERMISSION_NEEDED)
            continue
        }

        check(result.status() == AccessStatus.READY)
        val prepared = result.endpoint() as UsbEndpoint
        check(prepared.deviceId() == id && prepared.interfaceNumber() == target.interfaceNumber())
        check(prepared.androidFd() == -1)
        val channel = ALLBlue.open(prepared, interactive = false)
        try {
            channel.write(byteArrayOf(0x53))
            check(channel.readExact(1).single() == tag.code.toByte())
        } finally {
            channel.close()
        }
        val state = if (tag == 'A') AccessStatus.UNAVAILABLE else AccessStatus.READY
        check(ALLBlue.accessStatus(request).status() == state)
    }
}
