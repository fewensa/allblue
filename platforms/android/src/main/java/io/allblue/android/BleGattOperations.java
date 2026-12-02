package io.allblue.android;

final class BleGattOperations {
    enum OpKind {
        REQUEST_MTU,
        DISCOVER_SERVICES,
        ENABLE_NOTIFICATIONS,
        WRITE_CHAR,
        READ_CHAR,
        READ_RSSI
    }

    static final class GattOp {
        final OpKind kind;
        final String serviceUuid;
        final String charUuid;
        final int writeType;
        final byte[] payload;
        boolean completed;
        int busyRetries;

        GattOp(OpKind kind, String serviceUuid, String charUuid, int writeType, byte[] payload) {
            this.kind = kind;
            this.serviceUuid = serviceUuid;
            this.charUuid = charUuid;
            this.writeType = writeType;
            this.payload = payload;
        }
    }

    static void safeDisconnectAndClose(BleGattTransport gatt) {
        try {
            gatt.disconnect();
        } catch (RuntimeException ignored) {
            // Best-effort disconnect prior to releasing the clientIf slot.
        }
        try {
            gatt.close();
        } catch (RuntimeException ignored) {
            // Best-effort close to avoid leaking Android's 32-client GATT pool.
        }
    }

    private BleGattOperations() {}
}
