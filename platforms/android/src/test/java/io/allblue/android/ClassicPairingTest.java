package io.allblue.android;

import static android.bluetooth.BluetoothDevice.*;
import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class ClassicPairingTest {
    static final String TARGET = "12:34:56:78:9A:BC";
    static class Peer implements ClassicPairing.Peer {
        int state = BOND_NONE, starts, registrations, removals;
        ClassicPairing.Attempt attempt;
        Runnable action = () -> {};
        public int state() { return state; }
        public boolean start() { starts++; action.run(); return true; }
        public Runnable observe(ClassicPairing.Attempt a) {
            registrations++; attempt = a; return () -> removals++;
        }
    }

    @Test void passiveAndBondedNeverStartSystemUi() {
        Peer peer = new Peer();
        assertEquals(ClassicPairing.PAIRING_NEEDED, ClassicPairing.preparePeer(peer, TARGET, false, 100));
        peer.state = BOND_BONDED;
        assertEquals(ClassicPairing.READY, ClassicPairing.preparePeer(peer, TARGET, true, 100));
        assertEquals(0, peer.registrations);
        assertEquals(0, peer.starts);
    }

    @Test void onlyExactCurrentBondCompletesAndReceiverIsReleased() {
        Peer peer = new Peer();
        peer.action = () -> {
            peer.attempt.changed("22:22:22:22:22:22", BOND_BONDING, BOND_BONDED, BOND_BONDED);
            peer.attempt.changed(TARGET, BOND_BONDING, BOND_NONE, BOND_BONDING);
            assertEquals(1, peer.attempt.finished.getCount());
            peer.state = BOND_BONDED;
            peer.attempt.changed(TARGET, BOND_BONDING, BOND_BONDED, peer.state);
        };
        assertEquals(ClassicPairing.READY, ClassicPairing.preparePeer(peer, TARGET, true, 200));
        assertEquals(1, peer.removals);
        assertEquals(ClassicPairing.READY, ClassicPairing.preparePeer(peer, TARGET, false, 200));
        assertEquals(1, peer.starts);
    }

    @Test void timeoutAndRejectionRemainDistinctAndLateCallbackCannotSatisfyRetry() {
        Peer peer = new Peer();
        peer.state = BOND_BONDING;
        assertEquals(ClassicPairing.TIMEOUT, ClassicPairing.preparePeer(peer, TARGET, true, 5));
        assertEquals(0, peer.starts);
        ClassicPairing.Attempt late = peer.attempt;
        peer.state = BOND_NONE;
        peer.action = () -> {
            late.changed(TARGET, BOND_BONDING, BOND_BONDED, BOND_BONDED);
            assertEquals(1, peer.attempt.finished.getCount());
            peer.attempt.changed(TARGET, BOND_BONDING, BOND_NONE, BOND_NONE);
        };
        assertEquals(ClassicPairing.UNKNOWN, ClassicPairing.preparePeer(peer, TARGET, true, 200));
        assertEquals(2, peer.removals);
    }
}
