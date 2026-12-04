import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import io.allblue.java.ALLBlue;
import io.allblue.hid.ALLBlueHidDevice;
import io.allblue.hid.HidWriteReport;
import java.io.ByteArrayOutputStream;
import java.time.Duration;
import java.util.Arrays;
import java.util.concurrent.*;
import java.util.function.Predicate;

public class Smoke {
    static byte[] take(BlockingQueue<byte[]> packets, int count) throws Exception {
        var copy = new ByteArrayOutputStream();
        while (copy.size() < count) {
            var next = packets.poll(5, TimeUnit.SECONDS);
            if (next == null) throw new AssertionError("watch timed out");
            copy.write(next);
        }
        return copy.toByteArray();
    }
    static int id(String key) { return Integer.parseInt(System.getenv(key)); }

    static void bus(String kind) {
        var limit = Duration.ofSeconds(5);
        if (kind.equals("hid")) {
            var records = ALLBlueHidDevice.devices(d -> d.vid() == id("VHIL_HID_VID") && d.pid() == id("VHIL_HID_PID"));
            assert records.size() == 1;
            try (var device = ALLBlueHidDevice.open(records.get(0))) {
                byte[] data = new byte[64];
                Arrays.fill(data, (byte)0x53);
                var milestones = new java.util.concurrent.atomic.AtomicInteger();
                var sent = device.writeReport((byte)0, data, milestones::incrementAndGet);
                assert sent.outcome() == HidWriteReport.Outcome.SUCCESS;
                assert sent.confirmation() == HidWriteReport.Confirmation.OS_ACCEPTED;
                assert sent.confirmedBytes() == data.length && sent.unsubmittedBytes() == 0;
                assert Long.valueOf(0).equals(sent.submittedUnknownBytes());
                assert sent.observesSubmission() && milestones.get() == 1;
                var reply = device.readInputReport(64, limit);
                assert reply.reportId() == 0 && Arrays.equals(reply.data(), data);
            }
            return;
        }
        Endpoint endpoint;
        switch (kind) {
            case "ble": endpoint = BleEndpoint.builder(System.getenv("VHIL_BLE_ADDR")).build(); break;
            case "spp":
                String channel = System.getenv("VHIL_RFCOMM_CHANNEL");
                endpoint = ClassicEndpoint.builder(System.getenv("VHIL_SPP_ADDR")).secure(false)
                    .rfcommChannel(channel == null ? null : Integer.valueOf(channel)).build();
                break;
            case "usb": endpoint = UsbEndpoint.builder(id("VHIL_USB_VID"), id("VHIL_USB_PID")).build(); break;
            default: throw new IllegalArgumentException(kind);
        }
        try (var ch = ALLBlue.open(endpoint)) {
            byte[] data = {0, 83, (byte)255};
            ch.write(data, kind.equals("ble") ? WriteMode.IVT_FF03 : WriteMode.DEFAULT);
            assert Arrays.equals(ch.readExact(3, limit), data);
        }
    }

    public static void main(String[] args) throws Exception {
        String kind = System.getenv("VHIL_CASE");
        if (!kind.equals("serial")) { bus(kind); return; }
        Predicate<ALLBlueDevice> reject = d -> {
            assert d.toEndpoint() instanceof SerialEndpoint;
            return false;
        };
        assert ALLBlue.devices(Transport.SERIAL, reject).isEmpty();
        assert ALLBlueHidDevice.devices(info -> false).isEmpty();
        var packets = new LinkedBlockingQueue<byte[]>();
        var port = SerialEndpoint.builder(System.getenv("VHIL_PTY_PATH")).baudRate(115200).build();
        try (var scan = ALLBlue.discover(Transport.SERIAL, reject, d -> { throw new AssertionError(); });
             var ch = ALLBlue.open(port);
             var watch = ch.watch(packets::add);
             var states = ch.watchState(state -> {})) {
            assert ch.state() == ConnectionState.CONNECTED && ch.maxPacketSize() > 0;
            byte[] marker = {(byte) 0xa5};
            ch.write(marker);
            assert Arrays.equals(take(packets, 1), marker);
            ch.clearReadBuffer();
            assert ch.tryRead(1).length == 0;
            assert WriteMode.CUSTOM_FLOW.code() == 1000;
            ch.setCustomFlow(new CustomFlowConfig(256, 64, packet -> FlowDecision.NO_CHANGE));
            byte[] payload = new byte[256];
            for (int i = 0; i < payload.length; i++) payload[i] = (byte) i;
            ch.write(payload, WriteMode.CUSTOM_FLOW);
            var timeout = Duration.ofSeconds(5);
            assert Arrays.equals(ch.read(1, timeout), new byte[]{0});
            assert Arrays.equals(ch.readExact(255, timeout), Arrays.copyOfRange(payload, 1, 256));
            assert Arrays.equals(take(packets, 256), payload);
        }
    }
}
