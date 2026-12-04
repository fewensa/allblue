package io.allblue.java;

import io.allblue.core.ALLBlueException;
import io.allblue.core.NetworkBinding;
import io.allblue.core.SsidMatch;
import io.allblue.core.WifiHotspotConfig;
import io.allblue.core.WifiSecurity;
import java.time.Duration;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.assertThrows;

class ProcessNetworkBindingTest {
    @Test void desktopHostReportsUnsupported() {
        NetworkBinding selected = new NetworkBinding(null, 0, null, 42);
        WifiHotspotConfig wifi = new WifiHotspotConfig("Station", SsidMatch.EXACT,
                null, WifiSecurity.OPEN, true, Duration.ofSeconds(1));
        assertThrows(ALLBlueException.Unsupported.class, () -> ProcessNetworkBinding.acquire(selected));
        assertThrows(ALLBlueException.Unsupported.class, () -> ProcessNetworkBinding.acquire(wifi, true));
    }
}
