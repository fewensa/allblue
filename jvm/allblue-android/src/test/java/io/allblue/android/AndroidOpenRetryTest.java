package io.allblue.android;

import androidx.test.core.app.ApplicationProvider;
import io.allblue.core.*;
import io.allblue.core.endpoint.TcpEndpoint;
import java.net.ServerSocket;
import java.net.Socket;
import java.time.Duration;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.annotation.Config;
import static org.junit.Assert.*;

@RunWith(AllBlueRobolectricRunner.class)
@Config(sdk = 34)
public class AndroidOpenRetryTest {
    @Test public void optionBearingOpenUsesTheNativeChannel() throws Exception {
        ALLBlueAndroid.init(ApplicationProvider.getApplicationContext());
        try (ServerSocket server = new ServerSocket(0)) {
            TcpEndpoint endpoint = TcpEndpoint.builder("127.0.0.1", server.getLocalPort()).build();
            OpenRetry retry = new OpenRetry(2, Duration.ZERO, Duration.ofSeconds(2));
            try (ALLBlueChannel channel = ALLBlueAndroid.open(endpoint, false, retry);
                 Socket peer = server.accept()) {
                channel.write(new byte[]{37});
                assertEquals(37, peer.getInputStream().read());
            }
        }
    }
}
