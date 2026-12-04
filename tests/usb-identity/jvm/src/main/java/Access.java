import io.allblue.core.*;
import io.allblue.core.endpoint.UsbEndpoint;
import io.allblue.java.ALLBlue;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Objects;

final class Access {
    private static void expect(Object actual, Object expected) {
        if (!Objects.equals(actual, expected)) throw new AssertionError("Expected " + expected + ", got " + actual);
    }

    private static void borrowedDescriptor() {
        int fd = Integer.parseInt(System.getenv("USB_NATIVE_FD"));
        UsbEndpoint endpoint = UsbEndpoint.builder(0x1209, 1).deviceId("borrowed-fd").androidFd(fd).build();
        var result = ALLBlue.requestAccess(AccessRequest.open(endpoint));
        expect(result.status(), AccessStatus.READY);
        expect(((UsbEndpoint)result.endpoint()).androidFd(), fd);
        if (!Files.exists(Path.of("/proc/self/fd/" + fd))) throw new AssertionError("Caller FD closed");
    }

    public static void main(String[] args) {
        if (args.length == 1 && args[0].equals("--native-fd")) {
            borrowedDescriptor();
            return;
        }

        AccessRequest discovery = AccessRequest.discover(Transport.USB);
        expect(ALLBlue.accessStatus(discovery).status(), AccessStatus.READY);
        expect(ALLBlue.requestAccess(discovery).endpoint(), null);
        var devices = ALLBlue.devices(Transport.USB);
        expect(devices.size(), 2);
        String reply = System.getenv("USB_FIXTURE_REPLY");
        for (String id : new String[]{"attachment-a", "attachment-b"}) {
            var device = devices.stream().filter(d -> d.id().equals(id)).findFirst().orElseThrow();
            UsbEndpoint target = (UsbEndpoint)device.toEndpoint();
            AccessRequest request = AccessRequest.open(target);
            expect(ALLBlue.accessStatusAsync(request).join().status(), AccessStatus.PERMISSION_NEEDED);
            AccessResult result = ALLBlue.requestAccessAsync(request).join();
            if (reply != null) {
                expect(result.status(), AccessStatus.valueOf(reply.toUpperCase(java.util.Locale.ROOT)));
                expect(result.endpoint(), null);
                expect(ALLBlue.accessStatus(request).status(), AccessStatus.PERMISSION_NEEDED);
                continue;
            }

            expect(result.status(), AccessStatus.READY);
            UsbEndpoint prepared = (UsbEndpoint)result.endpoint();
            expect(prepared.deviceId(), id);
            expect(prepared.interfaceNumber(), target.interfaceNumber());
            expect(prepared.androidFd(), -1);
            try (var channel = ALLBlue.open(prepared, false, null)) {
                channel.write(new byte[]{0x53}, WriteMode.DEFAULT);
                expect(channel.readExact(1, Duration.ofSeconds(2))[0], (byte)Character.toUpperCase(id.charAt(id.length() - 1)));
            }
            expect(ALLBlue.accessStatus(request).status(),
                    id.endsWith("a") ? AccessStatus.UNAVAILABLE : AccessStatus.READY);
        }
    }
}
