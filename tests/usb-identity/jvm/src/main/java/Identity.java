import io.allblue.core.*;
import io.allblue.java.ALLBlue;
import java.time.Duration;

class Identity {
    public static void main(String[] args) {
        var devices = ALLBlue.devices(Transport.USB);
        for (String tag : new String[] {"A", "B"}) {
            var ep = devices.stream().filter(d -> d.id().contains("&" + tag.repeat(3) + "&"))
                    .findFirst().orElseThrow().toEndpoint();
            try (var ch = ALLBlue.open(ep)) {
                ch.write(new byte[] {0x53}, WriteMode.DEFAULT);
                if (ch.readExact(1, Duration.ofSeconds(2))[0] != tag.charAt(0))
                    throw new AssertionError("Wrong USB receipt");
            }
            if (tag.equals("A")) {
                try (var stale = ALLBlue.open(ep)) { throw new AssertionError("Stale selector opened"); }
                catch (ALLBlueException.NotFound expected) {}
            }
        }
    }
}
