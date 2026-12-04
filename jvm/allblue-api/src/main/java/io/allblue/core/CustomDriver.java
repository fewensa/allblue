package io.allblue.core;

/** Adapts one externally managed connection. Each open creates a distinct sink. */
public interface CustomDriver {
    enum Framing { STREAM, DATAGRAM }
    interface Sink {
        /** One ordered stream fragment or one complete datagram, according to framing(). */
        void receive(byte[] packet);
        /** Forward a BLE credit or peer-limit frame to the channel flow controller. */
        void receiveFlowControl(byte[] packet);
        void writeReady();
        void disconnect(DisconnectReason.Kind reason);
    }
    /** Valid during one writePacket invocation. Poll cancellation while waiting on external I/O. */
    interface Write {
        boolean isCancelled();
        void submitted();
        /** Record a confirmed prefix and whether more bytes may have reached the peer before throwing. */
        void progress(int confirmedBytes, boolean deliveryUnknown);
    }
    default Transport transport() { return Transport.ALL; }
    default Framing framing() { return Framing.STREAM; }
    default WriteReport.Confirmation confirmation() { return WriteReport.Confirmation.DRIVER_ACCEPTED; }
    default boolean observesSubmission() { return false; }
    void attach(Sink sink);
    /** Remove this attachment and wake its pending operations, including after a failed attach. */
    void detach(Sink sink);
    int maxPacketSize();
    default boolean isWriteReady() { return true; }
    int writePacket(byte[] packet, Write write);
    /** Called once for transferred ownership, including partial-open failure. */
    void close();
}
