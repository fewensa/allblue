package io.allblue.android;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.Build;
import android.os.Looper;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Android owns the bond dialog. Each blocking request observes only its own peer. */
public final class ClassicPairing {
    private ClassicPairing() {}

    // Values of the shared native AccessStatus.
    static final int READY = 0, PERMISSION_NEEDED = 1, PAIRING_NEEDED = 3, POWERED_OFF = 4,
            DENIED = 5, UNSUPPORTED = 6, UNKNOWN = 8, CANCELLED = 9, TIMEOUT = 10, UNAVAILABLE = 12;

    interface Peer {
        int state();
        boolean start();
        Runnable observe(Attempt attempt);
    }

    static final class Attempt {
        final String target;
        final CountDownLatch finished = new CountDownLatch(1);
        volatile int result = UNKNOWN;

        Attempt(String target) { this.target = target; }

        synchronized void changed(String address, int previous, int current, int observed) {
            if (!target.equalsIgnoreCase(address) || current != observed || finished.getCount() == 0) return;
            if (current == BluetoothDevice.BOND_BONDED) {
                result = READY;
            } else if (current == BluetoothDevice.BOND_NONE && previous == BluetoothDevice.BOND_BONDING) {
                // Android's public bond broadcast does not distinguish refusal and dismissal.
                result = UNKNOWN;
            } else {
                return;
            }
            finished.countDown();
        }
    }

    static int preparePeer(Peer peer, String address, boolean interactive, long timeoutMs) {
        if (peer.state() == BluetoothDevice.BOND_BONDED) return READY;
        if (!interactive) return PAIRING_NEEDED;
        if (timeoutMs <= 0) return TIMEOUT;
        long started = System.nanoTime();
        Attempt attempt = new Attempt(address);
        Runnable unregister = peer.observe(attempt);
        try {
            int state = peer.state(); // close the snapshot/registration race
            if (state == BluetoothDevice.BOND_BONDED) return READY;
            if (state != BluetoothDevice.BOND_BONDING && !peer.start()) {
                state = peer.state();
                if (state == BluetoothDevice.BOND_BONDED) return READY;
                if (state != BluetoothDevice.BOND_BONDING) return UNAVAILABLE;
            }
            long left = TimeUnit.MILLISECONDS.toNanos(timeoutMs) - (System.nanoTime() - started);
            return attempt.finished.await(Math.max(0, left), TimeUnit.NANOSECONDS) ? attempt.result : TIMEOUT;
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            return CANCELLED;
        } finally {
            unregister.run();
        }
    }

    /** address is empty for an adapter-only readiness check. */
    public static int prepare(String address, boolean interactive, long timeoutMs) {
        Context context = ALLBlueAndroidHost.getContextOrNull();
        if (context == null) return UNAVAILABLE;
        if (!ALLBlueAndroidHost.preflightClassicBonded().isGranted()) return PERMISSION_NEEDED;
        try {
            BluetoothManager manager = (BluetoothManager) context.getSystemService(Context.BLUETOOTH_SERVICE);
            BluetoothAdapter adapter = manager == null ? null : manager.getAdapter();
            if (adapter == null) return UNSUPPORTED;
            if (!adapter.isEnabled()) return POWERED_OFF;
            if (address.isEmpty()) return READY;
            BluetoothDevice device = adapter.getRemoteDevice(address);
            if (device.getBondState() == BluetoothDevice.BOND_BONDED) return READY;
            if (interactive && Looper.myLooper() == Looper.getMainLooper()) return -8;
            return preparePeer(new Peer() {
                public int state() { return device.getBondState(); }
                public boolean start() { return device.createBond(); }
                public Runnable observe(Attempt attempt) {
                    BroadcastReceiver receiver = new BroadcastReceiver() {
                        @Override public void onReceive(Context ctx, Intent intent) {
                            if (!BluetoothDevice.ACTION_BOND_STATE_CHANGED.equals(intent.getAction())) return;
                            @SuppressWarnings("deprecation")
                            BluetoothDevice seen = intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
                            if (seen == null || !device.equals(seen)) return;
                            try {
                                attempt.changed(seen.getAddress(), intent.getIntExtra(BluetoothDevice.EXTRA_PREVIOUS_BOND_STATE, -1),
                                        intent.getIntExtra(BluetoothDevice.EXTRA_BOND_STATE, -1), state());
                            } catch (SecurityException revoked) {
                                synchronized (attempt) {
                                    if (attempt.finished.getCount() != 0) {
                                        attempt.result = PERMISSION_NEEDED;
                                        attempt.finished.countDown();
                                    }
                                }
                            }
                        }
                    };
                    IntentFilter filter = new IntentFilter(BluetoothDevice.ACTION_BOND_STATE_CHANGED);
                    // Bluetooth runs under a privileged non-system UID. This is a protected
                    // framework broadcast; also verify the peer and re-read its actual state.
                    if (Build.VERSION.SDK_INT >= 33) context.registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED);
                    else context.registerReceiver(receiver, filter);
                    return () -> context.unregisterReceiver(receiver);
                }
            }, address, interactive, timeoutMs);
        } catch (SecurityException denied) {
            return DENIED;
        } catch (IllegalArgumentException invalid) {
            return -1;
        }
    }
}
