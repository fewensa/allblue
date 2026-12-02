package contract;

import io.allblue.core.ALLBlueChannel;
import io.allblue.hid.ALLBlueHidDevice;
import java.lang.reflect.Constructor;
import java.util.Arrays;

final class Peer {
    static { System.load(System.getProperty("contract.bridge")); }
    private long address;
    private static native long[] open(int cap, int mode, int mtu, boolean fallback, int features);
    private static native int control(long peer, String op, int a, int b, byte[] payload);

    Object wrap(String name, long[] handles) throws Exception {
        if (handles == null || handles[0] == 0 || handles[1] == 0) throw new AssertionError("Peer open failed");
        address = handles[0];
        Constructor<?> ctor = Class.forName(name).getDeclaredConstructor(long.class);
        ctor.setAccessible(true);
        return ctor.newInstance(handles[1]);
    }
    ALLBlueChannel channel(int cap, int mode, int mtu, boolean fallback) throws Exception {
        return (ALLBlueChannel)wrap("io.allblue.java.NativeChannel", open(cap, mode, mtu, fallback, -1));
    }
    ALLBlueHidDevice hid(int features) throws Exception {
        return (ALLBlueHidDevice)wrap("io.allblue.hid.ALLBlueHidDevice", open(0, 0, 0, false, features));
    }
    void apply(String op, String... args) {
        boolean data = Arrays.asList("PEER_PUSH_RX", "PEER_PUSH_FLOW", "PEER_SCHEDULE_RX", "PEER_SCHEDULE_FLOW",
                "PEER_FLOW_AFTER_TX", "ASSERT_PACKET", "ASSERT_OUTPUT", "PEER_INPUT").contains(op);
        byte[] bytes = data ? Runner.bytes(args[args.length - 1]) : new byte[0];
        int arg = args.length == 0 || data && args.length == 1 ? 0 : Integer.parseInt(args[0]);
        int second = op.equals("PEER_TX_RULE") ? Integer.parseInt(args[1]) : 0;
        Runner.equal(control(address, op, arg, second, bytes), 0);
    }
}
