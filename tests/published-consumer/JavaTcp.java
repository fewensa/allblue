import io.allblue.core.endpoint.TcpEndpoint;
import io.allblue.java.ALLBlue;
import java.time.Duration;

public final class JavaTcp {
    static void exchange(TcpEndpoint endpoint) {
        try (var channel = ALLBlue.open(endpoint)) {
            channel.writeAsync(new byte[] {0x41}).join();
            var reply = channel.readExactAsync(1, Duration.ofSeconds(5)).join();
            if (reply[0] != 0x42) throw new AssertionError("Incorrect TCP reply");
        }
    }
}
