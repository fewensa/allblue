package io.allblue.android;

import android.bluetooth.BluetoothGattCharacteristic;
import io.allblue.android.BleGattOperations.GattOp;
import io.allblue.android.BleGattOperations.OpKind;

/** One OS write and its eventual GATT callback. A cancelled waiter leaves the OS slot occupied. */
final class BleGattTrackedWrite extends GattOp {
    static final int PENDING = Integer.MIN_VALUE;
    final long id;
    private int status = PENDING;

    private BleGattTrackedWrite(long id, String service, String characteristic, boolean response, byte[] payload) {
        super(OpKind.WRITE_CHAR, service, characteristic, response
                ? BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                : BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE, payload);
        this.id = id;
    }

    // Called through the optional JNI method table. JNI supplies normalized UUIDs and owns payload.
    static int submit(long handle, long id, String service, String characteristic, boolean response, byte[] payload) {
        BleGattSession session = ALLBlueBleBridge.session(handle);
        return session == null ? ALLBlueBleBridge.ERR_DISCONNECTED
                : session.tryTrackedWrite(new BleGattTrackedWrite(id, service, characteristic, response, payload));
    }

    static int await(long handle, long id) {
        BleGattSession session = ALLBlueBleBridge.session(handle);
        if (session == null || session.isClosed()) return ALLBlueBleBridge.ERR_DISCONNECTED;
        BleGattTrackedWrite op = session.trackedWrite;
        return op == null || op.id != id ? ALLBlueBleBridge.ERR_INVALID_ARG : op.awaitStatus();
    }

    static void release(long handle, long id) {
        BleGattSession session = ALLBlueBleBridge.session(handle);
        if (session != null) session.releaseTrackedWrite(id);
    }

    synchronized void complete(int result) {
        status = result;
        notifyAll();
    }

    private synchronized int awaitStatus() {
        if (status == PENDING) {
            try {
                wait(10); // Recheck the native cancellation ticket between waits.
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                return -11;
            }
        }
        return status;
    }
}
