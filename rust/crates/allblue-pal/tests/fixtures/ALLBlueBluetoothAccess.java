package io.allblue.android;

public final class ALLBlueBluetoothAccess {
    public static int begin(int op, int transport, String peer, boolean interactive) {
        throw new AssertionError("The silent LAN gate invoked the Bluetooth request method");
    }

    public static int poll(int ticket, int wait) {
        throw new AssertionError("The silent LAN gate polled an access request");
    }

    public static void release(int ticket) {
        throw new AssertionError("The silent LAN gate released an access request");
    }

    public static int lanAllowed(String peer, long network) {
        if (network != 0x123456789L) throw new AssertionError("Wrong network handle");
        if (peer.equals("192.168.10.8")) return 0;
        if (peer.equals("8.8.8.8")) return 1;
        throw new AssertionError("Wrong peer address");
    }
}
