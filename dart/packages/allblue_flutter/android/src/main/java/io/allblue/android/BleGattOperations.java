package io.allblue.android;

import java.util.Locale;

final class BleGattOperations {
    enum OpKind {
        REQUEST_MTU,
        DISCOVER_SERVICES,
        ENABLE_NOTIFICATIONS,
        WRITE_CHAR,
        READ_CHAR,
        READ_RSSI
    }

    static class GattOp {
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

    static GattOp writeOp(String service, String characteristic, boolean response, byte[] payload) {
        int type = response ? android.bluetooth.BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                : android.bluetooth.BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE;
        return new GattOp(OpKind.WRITE_CHAR, service, characteristic, type, payload.clone());
    }

    static int send(BleGattTransport gatt, GattOp op, int sdkInt, Object queueLock) {
        try {
            if (sdkInt < ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) {
                synchronized (queueLock) {
                    return gatt.writeCharacteristic(op.serviceUuid, op.charUuid, op.writeType, op.payload, sdkInt);
                }
            }
            return gatt.writeCharacteristic(op.serviceUuid, op.charUuid, op.writeType, op.payload, sdkInt);
        } catch (SecurityException denied) {
            return ALLBlueBleBridge.ERR_PERMISSION;
        } catch (RuntimeException failed) {
            return ALLBlueBleBridge.ERR_IO;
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

    static String normalizeUuid(String uuid) {
        return uuid.trim().toLowerCase(Locale.ROOT);
    }

    static String charKey(String serviceUuid, String charUuid) {
        return serviceUuid + "/" + charUuid;
    }

    private BleGattOperations() {}
}
