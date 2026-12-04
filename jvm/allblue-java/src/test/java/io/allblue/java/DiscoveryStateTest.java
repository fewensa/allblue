package io.allblue.java;

import io.allblue.core.*;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.time.Duration;
import java.util.Collections;
import java.util.concurrent.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class DiscoveryStateTest {
    @Test void overlappingNetworkSearchesShareActivity() throws Exception {
        String host = "127.0.0.1";
        BlockingQueue<Boolean> states = new LinkedBlockingQueue<>();
        try (DatagramSocket peer = new DatagramSocket(0, InetAddress.getByName(host));
             WatchSubscription watch = ALLBlue.watchDiscoveryState(Transport.NET, states::add)) {
            assertEquals(Boolean.FALSE, states.poll(3, TimeUnit.SECONDS));
            UdpProbeSpec probe = new UdpProbeSpec(peer.getLocalPort(), new byte[]{1},
                    UdpProbeTarget.UNICAST, host, Duration.ofSeconds(1), 0);
            NetDiscoveryOptions options = new NetDiscoveryOptions(new NetworkBinding(null, 0, host, 0),
                    Collections.singletonList(probe), Collections.emptyList(), Collections.emptyList(), null);
            try (WatchSubscription first = ALLBlue.discover(options, d -> {})) {
                assertEquals(Boolean.TRUE, states.poll(3, TimeUnit.SECONDS));
                try (WatchSubscription second = ALLBlue.discover(options, d -> {})) {
                    first.close();
                    assertTrue(ALLBlue.isDiscovering(Transport.ALL));
                    assertTrue(ALLBlue.isDiscovering(Transport.NET));
                }
            }
            assertEquals(Boolean.FALSE, states.poll(3, TimeUnit.SECONDS));
            assertFalse(ALLBlue.isDiscovering(Transport.NET));
        }
    }
}
