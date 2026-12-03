package io.allblue.jni;

/** Native callbacks only borrow their input until they return. */
public abstract class Events {
    public void packet(int id, byte[] data) {}
    public void receivedPacket(byte[] data, String serviceUuid, String characteristicUuid) {}
    public void receivedPacket(byte[] data, String service, String characteristic, int kind,
                               String remoteIp, int remotePort, String source) {
        receivedPacket(data, service, characteristic);
    }
    public void complete() {}
    public void state(int state) {}
    public void device(DeviceRecord device) {}
    public long flow(byte[] data) { return 0; }
}
